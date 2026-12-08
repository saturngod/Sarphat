#!/usr/bin/env bash
# Build sarphat-mlx-server (native/mlx/, Howard on MLX for the Rust app) and
# copy it to ./bin/ with its MLX Metal shader bundle (bundled into packaged builds).
#
#   scripts/build_mlx_server.sh
#
# Apple silicon macOS only. Needs Xcode: SwiftPM alone cannot compile MLX's
# Metal shaders, so this builds with xcodebuild.
set -euo pipefail

if [ "$(uname -s)" != "Darwin" ] || [ "$(uname -m)" != "arm64" ]; then
  echo "sarphat-mlx-server is for Apple silicon Macs only." >&2
  exit 1
fi

repo="$(cd "$(dirname "$0")/.." && pwd)"
pkg="$repo/native/mlx"
derived="$pkg/.build/xcode"

(cd "$pkg" && xcodebuild build \
  -scheme sarphat-mlx-server \
  -configuration Release \
  -destination 'platform=macOS,arch=arm64' \
  -derivedDataPath "$derived" \
  -skipPackagePluginValidation \
  ONLY_ACTIVE_ARCH=YES | grep -E '^(error|warning: unable|\*\*)' || true)

products="$derived/Build/Products/Release"
if [ ! -x "$products/sarphat-mlx-server" ]; then
  echo "sarphat-mlx-server not found after build (see xcodebuild output above)" >&2
  exit 1
fi

mkdir -p "$repo/bin"
cp "$products/sarphat-mlx-server" "$repo/bin/"
# Resource bundles (mlx-swift_Cmlx.bundle holds default.metallib) must sit next to the binary.
for b in "$products"/*.bundle; do
  [ -e "$b" ] || continue
  rm -rf "$repo/bin/$(basename "$b")"
  cp -R "$b" "$repo/bin/"
done
echo "Installed $repo/bin/sarphat-mlx-server"
