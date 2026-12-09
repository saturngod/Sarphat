#!/usr/bin/env bash
# Bump Sarphat's version, commit, tag v<version> and push the tag,
# which starts the release build in .github/workflows/ci.yml.
#
#   scripts/release.sh patch            # 0.1.0 -> 0.1.1
#   scripts/release.sh minor            # 0.1.0 -> 0.2.0
#   scripts/release.sh major            # 0.1.0 -> 1.0.0
#   scripts/release.sh 0.3.0-beta.1     # explicit version (hyphen = pre-release)
#
# Options:
#   --no-push       commit and tag locally, don't push
#   --allow-dirty   allow other uncommitted changes (only the version files are committed)
#   --dry-run       show what would change, touch nothing
#   -y, --yes       don't ask for confirmation
#
# The version lives in Cargo.toml ([workspace.package]) and Cargo.lock.
# The build number (macOS CFBundleVersion) is the release workflow run number.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

MANIFEST="Cargo.toml"
LOCK="Cargo.lock"
REMOTE="${REMOTE:-origin}"

bump="" push=1 allow_dirty=0 dry_run=0 yes=0
while [ $# -gt 0 ]; do
  case "$1" in
    --no-push) push=0 ;;
    --allow-dirty) allow_dirty=1 ;;
    --dry-run|-n) dry_run=1 ;;
    -y|--yes) yes=1 ;;
    -h|--help) sed -n '2,17p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
    -*) echo "Unknown option: $1" >&2; exit 2 ;;
    *) [ -z "$bump" ] || { echo "Only one version argument" >&2; exit 2; }; bump="$1" ;;
  esac
  shift
done

die() { echo "error: $*" >&2; exit 1; }

current="$(sed -nE 's/^version = "([^"]+)"/\1/p' "$MANIFEST" | head -1)"
[ -n "$current" ] || die "no version in $MANIFEST"

semver='^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.]+)?$'
base="${current%%-*}"
IFS=. read -r major minor patch <<< "$base"
case "$bump" in
  "") die "give a version: patch, minor, major or an explicit 1.2.3" ;;
  major) new="$((major + 1)).0.0" ;;
  minor) new="$major.$((minor + 1)).0" ;;
  patch)
    # 0.2.0-beta.1 -> 0.2.0 (finish the pre-release); 0.2.0 -> 0.2.1
    if [ "$current" != "$base" ]; then new="$base"; else new="$major.$minor.$((patch + 1))"; fi ;;
  *) new="${bump#v}" ;;
esac
[[ "$new" =~ $semver ]] || die "'$new' is not a version like 1.2.3 or 1.2.3-beta.1"

tag="v$new"
branch="$(git rev-parse --abbrev-ref HEAD)"

echo "Version: $current -> $new"
echo "Tag:     $tag (branch $branch)"
[ "$push" = 1 ] && echo "Push:    $branch and $tag to $REMOTE" || echo "Push:    no"

# ---- checks
git rev-parse -q --verify "refs/tags/$tag" > /dev/null && die "tag $tag already exists locally"
if [ "$push" = 1 ] && git ls-remote --exit-code --tags "$REMOTE" "refs/tags/$tag" > /dev/null 2>&1; then
  die "tag $tag already exists on $REMOTE"
fi
[ "$branch" != "HEAD" ] || die "detached HEAD; check out a branch first"

dirty="$(git status --porcelain --untracked-files=no -- . ":!$MANIFEST" ":!$LOCK")"
if [ -n "$dirty" ]; then
  if [ "$allow_dirty" = 1 ]; then
    echo "warning: uncommitted changes will NOT be in $tag:" >&2
    echo "$dirty" | sed 's/^/  /' >&2
  else
    echo "$dirty" | sed 's/^/  /' >&2
    die "working tree has uncommitted changes; commit them first or pass --allow-dirty"
  fi
fi

if [ "$dry_run" = 1 ]; then
  echo "(dry run: nothing changed)"
  exit 0
fi

if [ "$yes" = 0 ]; then
  read -r -p "Continue? [y/N] " answer
  [[ "$answer" =~ ^[Yy]$ ]] || { echo "Aborted."; exit 1; }
fi

# ---- write
# The [workspace.package] version (the first top-level `version =`).
perl -pi -e 'if (!$done && /^version = "/) { s/^version = ".*"/version = "'"$new"'"/; $done = 1 }' "$MANIFEST"
# The workspace crates in the lock file: `name = "sarphat"` or `"sarphat-*"` followed by its version line.
perl -0pi -e 's/(\nname = "sarphat(?:-[a-z]+)?"\nversion = ")[^"]*(")/${1}'"$new"'${2}/g' "$LOCK"
grep -q "^version = \"$new\"" "$MANIFEST" || die "failed to update $MANIFEST"
# Every workspace crate in the lock must now carry the new version (CI builds with --locked).
want="$(grep -c "^name = \"sarphat\(-[a-z]*\)\{0,1\}\"$" "$LOCK")"
got="$(grep -A1 "^name = \"sarphat\(-[a-z]*\)\{0,1\}\"$" "$LOCK" | grep -c "^version = \"$new\"$")"
[ "$want" -gt 0 ] && [ "$got" = "$want" ] || die "$LOCK: $got of $want sarphat crates at $new"

files=("$MANIFEST" "$LOCK")
git add -- "${files[@]}"
git commit -m "Release $new" -- "${files[@]}"
git tag -a "$tag" -m "Sarphat $new"
echo "Created commit and tag $tag"

if [ "$push" = 1 ]; then
  git push "$REMOTE" "$branch"
  git push "$REMOTE" "$tag"
  url="$(git remote get-url "$REMOTE" | sed -E 's#^git@([^:]+):#https://\1/#; s#\.git$##')"
  echo "Pushed. Release build: $url/actions/workflows/ci.yml"
else
  echo "Not pushed. When ready:"
  echo "  git push $REMOTE $branch && git push $REMOTE $tag"
fi
