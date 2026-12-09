#!/usr/bin/env bash
# Build release binaries and package Sarphat for the current platform.
#
#   packaging/package.sh <target-name> [version]
#
# target-name: macos-arm64 | windows-x64 | windows-arm64 | linux-x64 | linux-arm64
# Output in dist/:
#   macOS:   Sarphat.app (and the DMG, built by the release workflow after signing)
#   Windows: Sarphat-<version>-<target>.zip  (Sarphat.exe, bin/sarphat.exe CLI, qwentts binaries)
#   Linux:   Sarphat-<version>-<target>.tar.gz (same, plus .desktop file and icon)
# The GUI and the CLI differ only by case, so the CLI always lives in bin/
# (macOS and Windows file systems are case-insensitive).
# The CLI is also shipped on its own: sarphat-cli-<version>-<target>.(zip|tar.gz).
# Howard GGUF binaries are taken from ./bin (scripts/build_qwentts.sh) when present
# (Windows, Linux; not Apple silicon, where Howard runs on MLX).
# On Apple silicon the app also carries mlx.metallib (MLX's GPU kernels, for Howard on MLX).
set -euo pipefail

name="${1:?target name}"
here="$(cd "$(dirname "$0")" && pwd)"
repo="$(cd "$here/.." && pwd)"
version="${2:-$(sed -nE 's/^version = "([^"]+)"/\1/p' "$repo/Cargo.toml" | head -1)}"
build="${SARPHAT_BUILD:-1}"
bundle_id="${SARPHAT_BUNDLE_ID:-app.myanmars.sarphat}"
dist="$repo/dist"
exe=""
case "$(uname -s)" in MINGW*|MSYS*|CYGWIN*) exe=".exe" ;; esac

cd "$repo"
cargo build --release --locked -p sarphat -p sarphat-cli
rel="$repo/target/release"
rm -rf "$dist" && mkdir -p "$dist"

copy_qwentts() { # $1 = destination folder
  mkdir -p "$1"
  # Apple silicon runs Howard on MLX inside the app; GGUF is for the other platforms.
  if [ "$(uname -s)" = Darwin ] && [ "$(uname -m)" = arm64 ]; then return 0; fi
  for b in qwen-tts sarphat-tts-server; do
    if [ -f "$repo/bin/$b$exe" ]; then cp "$repo/bin/$b$exe" "$1/"; fi
  done
  # ggml shared libraries, if the build produced any
  find "$repo/bin" -maxdepth 1 \( -name '*.dylib' -o -name '*.so*' -o -name '*.dll' \) -exec cp {} "$1/" \; 2>/dev/null || true
}

case "$name" in
  macos-*)
    app="$dist/Sarphat.app"
    mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources/bin"
    cp "$rel/sarphat" "$app/Contents/MacOS/Sarphat"
    cp "$rel/sarphat-cli" "$app/Contents/Resources/bin/sarphat"
    cp "$here/icon.icns" "$app/Contents/Resources/icon.icns"
    # Howard on MLX runs inside the app; MLX loads its GPU kernels from here.
    if [ "$(uname -m)" = arm64 ]; then
      # Newest one: cargo keeps an mlx-sys build per feature set.
      metallib="$(find "$rel/build" -path "*mlx-sys*/out/build/lib/mlx.metallib" -print0 2>/dev/null | xargs -0 ls -t 2>/dev/null | head -1 || true)"
      if [ -z "$metallib" ]; then
        echo "mlx.metallib not found under $rel/build (did cargo build the mlx-sys crate?)" >&2
        exit 1
      fi
      cp "$metallib" "$app/Contents/Resources/mlx.metallib"
    fi
    copy_qwentts "$app/Contents/Resources/bin"
    cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>Sarphat</string>
  <key>CFBundleDisplayName</key><string>Sarphat</string>
  <key>CFBundleIdentifier</key><string>$bundle_id</string>
  <key>CFBundleExecutable</key><string>Sarphat</string>
  <key>CFBundleIconFile</key><string>icon.icns</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>CFBundleVersion</key><string>$build</string>
  <key>LSMinimumSystemVersion</key><string>13.0</string>
  <key>LSApplicationCategoryType</key><string>public.app-category.books</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSMicrophoneUsageDescription</key><string>Sarphat records a short clip when you add your own voice.</string>
  <key>CFBundleDocumentTypes</key>
  <array><dict>
    <key>CFBundleTypeName</key><string>EPUB book</string>
    <key>CFBundleTypeRole</key><string>Viewer</string>
    <key>LSItemContentTypes</key><array><string>org.idpf.epub-container</string></array>
    <key>CFBundleTypeExtensions</key><array><string>epub</string></array>
  </dict></array>
</dict>
</plist>
PLIST
    (cd "$dist" && mkdir cli && cp "$rel/sarphat-cli" cli/sarphat && tar czf "sarphat-cli-$version-$name.tar.gz" -C cli sarphat && rm -rf cli)
    ;;
  windows-*)
    out="$dist/Sarphat"
    mkdir -p "$out"
    cp "$rel/sarphat.exe" "$out/Sarphat.exe"
    copy_qwentts "$out/bin"
    cp "$rel/sarphat-cli.exe" "$out/bin/sarphat.exe"
    (cd "$dist" && 7z a -tzip "Sarphat-$version-$name.zip" Sarphat > /dev/null \
      && 7z a -tzip "sarphat-cli-$version-$name.zip" ./Sarphat/bin/sarphat.exe > /dev/null)
    ;;
  linux-*)
    out="$dist/Sarphat"
    mkdir -p "$out"
    cp "$rel/sarphat" "$out/Sarphat"
    cp "$here/sarphat.desktop" "$out/sarphat.desktop"
    cp "$here/icon.png" "$out/sarphat.png"
    copy_qwentts "$out/bin"
    cp "$rel/sarphat-cli" "$out/bin/sarphat"
    (cd "$dist" && tar czf "Sarphat-$version-$name.tar.gz" Sarphat \
      && tar czf "sarphat-cli-$version-$name.tar.gz" -C Sarphat/bin sarphat)
    ;;
  *) echo "unknown target $name" >&2; exit 2 ;;
esac
echo "Packaged Sarphat $version for $name in $dist"
ls -la "$dist"
