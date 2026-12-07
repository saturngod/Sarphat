#!/usr/bin/env bash
# Sign a PyInstaller-built .app for Developer ID distribution (hardened runtime),
# optionally embedding a provisioning profile.
#
#   scripts/macos_sign.sh <App.app> <signing identity> <entitlements.plist> [profile.provisionprofile]
#
# Signs inside-out: every Mach-O file, then nested .framework/.app bundles (deepest
# first), then the app itself. When a profile is given it is copied to
# Contents/embedded.provisionprofile and its application/team identifiers are added
# to the app's entitlements (they must match, or macOS refuses to launch the app).
set -euo pipefail

APP="${1:?app path}"
IDENTITY="${2:?signing identity}"
ENTITLEMENTS="${3:?entitlements plist}"
PROFILE="${4:-}"

WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
APP_ENT="$WORK/app.entitlements"
cp "$ENTITLEMENTS" "$APP_ENT"

INFO="$APP/Contents/Info.plist"
BUNDLE_ID="$(/usr/libexec/PlistBuddy -c "Print :CFBundleIdentifier" "$INFO")"
MAIN_EXE="$APP/Contents/MacOS/$(/usr/libexec/PlistBuddy -c "Print :CFBundleExecutable" "$INFO")"
echo "Bundle ID: $BUNDLE_ID"

if [ -n "$PROFILE" ]; then
  echo "Embedding provisioning profile"
  security cms -D -i "$PROFILE" > "$WORK/profile.plist"
  pb() { /usr/libexec/PlistBuddy -c "Print :$1" "$WORK/profile.plist" 2>/dev/null || true; }

  TEAM_ID="$(pb "Entitlements:com.apple.developer.team-identifier")"
  APP_ID="$(pb "Entitlements:com.apple.application-identifier")"
  [ -n "$APP_ID" ] || APP_ID="$(pb "Entitlements:application-identifier")"
  if [ -z "$TEAM_ID" ] || [ -z "$APP_ID" ]; then
    echo "::error::The provisioning profile has no team or application identifier" >&2
    exit 1
  fi
  # A wildcard profile (TEAMID.*) covers any bundle ID.
  case "$APP_ID" in
    *.\*) APP_ID="$TEAM_ID.$BUNDLE_ID" ;;
  esac
  if [ "$APP_ID" != "$TEAM_ID.$BUNDLE_ID" ]; then
    echo "::error::Profile is for $APP_ID but the app's bundle ID is $BUNDLE_ID (set the MACOS_BUNDLE_ID variable)" >&2
    exit 1
  fi
  echo "Profile: $(pb Name) (expires $(pb ExpirationDate))"

  cp "$PROFILE" "$APP/Contents/embedded.provisionprofile"
  /usr/libexec/PlistBuddy -c "Add :com.apple.application-identifier string $APP_ID" "$APP_ENT"
  /usr/libexec/PlistBuddy -c "Add :com.apple.developer.team-identifier string $TEAM_ID" "$APP_ENT"
fi

sign() {
  codesign --force --timestamp --options runtime --sign "$IDENTITY" "$@"
}

# Deepest paths first, so nested code is signed before what contains it.
by_depth() { awk -F/ '{ print NF "\t" $0 }' | sort -rn | cut -f2-; }

echo "Signing Mach-O files"
count=0
while IFS= read -r f; do
  [ "$f" = "$MAIN_EXE" ] && continue
  desc="$(file -b "$f")"
  case "$desc" in
    *Mach-O*executable*) sign --entitlements "$ENTITLEMENTS" "$f" ;;  # bin/qwen-tts, QtWebEngineProcess, ...
    *Mach-O*) sign "$f" ;;
    *) continue ;;
  esac
  count=$((count + 1))
done < <(find "$APP/Contents" -type f | by_depth)
echo "Signed $count Mach-O files"

echo "Signing nested bundles"
while IFS= read -r b; do
  case "$b" in
    *.app) sign --entitlements "$ENTITLEMENTS" "$b" ;;
    *) sign "$b" ;;
  esac
done < <(find "$APP/Contents" -type d \( -name "*.framework" -o -name "*.app" \) | by_depth)

echo "Signing $APP"
sign --entitlements "$APP_ENT" "$APP"

codesign --verify --deep --strict --verbose=2 "$APP"
codesign --display --entitlements - "$APP"
