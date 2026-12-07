#!/usr/bin/env bash
# Bump Sarphat's version and build number, commit, tag v<version> and push the tag,
# which starts .github/workflows/release.yml.
#
#   scripts/release.sh patch            # 0.1.0 -> 0.1.1, build +1
#   scripts/release.sh minor            # 0.1.0 -> 0.2.0, build +1
#   scripts/release.sh major            # 0.1.0 -> 1.0.0, build +1
#   scripts/release.sh 0.3.0-beta.1     # explicit version (hyphen = pre-release)
#   scripts/release.sh                  # keep the version, build +1 (re-tag needs a new version)
#
# Options:
#   --build N       set the build number instead of incrementing it
#   --no-push       commit and tag locally, don't push
#   --allow-dirty   allow other uncommitted changes (only the version files are committed)
#   --dry-run       show what would change, touch nothing
#   -y, --yes       don't ask for confirmation
#
# The version lives in pyproject.toml and sarphat/__init__.py (__version__), the build
# number in sarphat/__init__.py (__build__, used as the macOS CFBundleVersion).
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

INIT="sarphat/__init__.py"
PYPROJECT="pyproject.toml"
LOCK="uv.lock"
REMOTE="${REMOTE:-origin}"

bump="" build="" push=1 allow_dirty=0 dry_run=0 yes=0
while [ $# -gt 0 ]; do
  case "$1" in
    --build) build="${2:?--build needs a number}"; shift ;;
    --build=*) build="${1#*=}" ;;
    --no-push) push=0 ;;
    --allow-dirty) allow_dirty=1 ;;
    --dry-run|-n) dry_run=1 ;;
    -y|--yes) yes=1 ;;
    -h|--help) sed -n '2,21p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
    -*) echo "Unknown option: $1" >&2; exit 2 ;;
    *) [ -z "$bump" ] || { echo "Only one version argument" >&2; exit 2; }; bump="$1" ;;
  esac
  shift
done

die() { echo "error: $*" >&2; exit 1; }

current="$(sed -nE 's/^__version__ = "([^"]+)"/\1/p' "$INIT")"
current_build="$(sed -nE 's/^__build__ = ([0-9]+)/\1/p' "$INIT")"
[ -n "$current" ] || die "no __version__ in $INIT"
[ -n "$current_build" ] || die "no __build__ in $INIT"

semver='^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.]+)?$'
base="${current%%-*}"
IFS=. read -r major minor patch <<< "$base"
case "$bump" in
  "") new="$current" ;;
  major) new="$((major + 1)).0.0" ;;
  minor) new="$major.$((minor + 1)).0" ;;
  patch)
    # 0.2.0-beta.1 -> 0.2.0 (finish the pre-release); 0.2.0 -> 0.2.1
    if [ "$current" != "$base" ]; then new="$base"; else new="$major.$minor.$((patch + 1))"; fi ;;
  *) new="${bump#v}" ;;
esac
[[ "$new" =~ $semver ]] || die "'$new' is not a version like 1.2.3 or 1.2.3-beta.1"

if [ -n "$build" ]; then
  [[ "$build" =~ ^[0-9]+$ ]] || die "build number must be a whole number"
  [ "$build" -gt "$current_build" ] || echo "warning: build $build is not above the current $current_build" >&2
else
  build=$((current_build + 1))
fi

tag="v$new"
branch="$(git rev-parse --abbrev-ref HEAD)"

echo "Version: $current -> $new"
echo "Build:   $current_build -> $build"
echo "Tag:     $tag (branch $branch)"
[ "$push" = 1 ] && echo "Push:    $branch and $tag to $REMOTE" || echo "Push:    no"

# ---- checks
git rev-parse -q --verify "refs/tags/$tag" > /dev/null && die "tag $tag already exists locally"
if [ "$push" = 1 ] && git ls-remote --exit-code --tags "$REMOTE" "refs/tags/$tag" > /dev/null 2>&1; then
  die "tag $tag already exists on $REMOTE"
fi
[ "$branch" != "HEAD" ] || die "detached HEAD; check out a branch first"

dirty="$(git status --porcelain --untracked-files=no -- . ":!$INIT" ":!$PYPROJECT" ":!$LOCK")"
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
perl -pi -e "s/^__version__ = \".*\"/__version__ = \"$new\"/; s/^__build__ = \\d+/__build__ = $build/" "$INIT"
# Only the [project] version line (the first top-level `version =`).
perl -pi -e 'if (!$done && /^version = "/) { s/^version = ".*"/version = "'"$new"'"/; $done = 1 }' "$PYPROJECT"
if [ -f "$LOCK" ]; then
  # The editable sarphat package entry: `name = "sarphat"` followed by its version line.
  perl -0pi -e 's/(\nname = "sarphat"\nversion = ")[^"]*(")/${1}'"$new"'${2}/' "$LOCK"
fi

grep -q "^__version__ = \"$new\"" "$INIT" || die "failed to update $INIT"
grep -q "^__build__ = $build\$" "$INIT" || die "failed to update build in $INIT"
grep -q "^version = \"$new\"" "$PYPROJECT" || die "failed to update $PYPROJECT"

files=("$INIT" "$PYPROJECT")
[ -f "$LOCK" ] && files+=("$LOCK")
git add -- "${files[@]}"
git commit -m "Release $new (build $build)" -- "${files[@]}"
git tag -a "$tag" -m "Sarphat $new (build $build)"
echo "Created commit and tag $tag"

if [ "$push" = 1 ]; then
  git push "$REMOTE" "$branch"
  git push "$REMOTE" "$tag"
  url="$(git remote get-url "$REMOTE" | sed -E 's#^git@([^:]+):#https://\1/#; s#\.git$##')"
  echo "Pushed. Release build: $url/actions/workflows/release.yml"
else
  echo "Not pushed. When ready:"
  echo "  git push $REMOTE $branch && git push $REMOTE $tag"
fi
