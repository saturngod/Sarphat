#!/usr/bin/env bash
# Build the NeuTTS runtime (English voices, NeuTTS Mini 1) as a shared library and copy it,
# with its text data and licenses, to ./bin/neutts/ (bundled into packaged builds).
#
#   scripts/build_neutts.sh [--jobs N]
#
# Source: https://github.com/neuphonic/neutts (NeuTTS Open License 1.1), pinned to a commit.
# The library's usage reporting is compiled out: NEUTTS_TELEMETRY_DEFAULT=-1 (never) and no
# report address. The Chinese and Japanese text front-ends are left out.
#
# Needs git, CMake 3.20+ and a C++20 compiler. On Windows, run it from Git Bash; it needs
# Visual Studio's "C++ Clang tools". The build downloads ICU's sources, pinned by checksum.
set -euo pipefail

REPO="https://github.com/neuphonic/neutts.git"
COMMIT="dfd1c3c88297c190f69ca6b7f7b3431373a211fa"
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
SRC="$ROOT/vendor/neutts"
DEST="$ROOT/bin/neutts"

jobs="$(getconf _NPROCESSORS_ONLN 2>/dev/null || echo 4)"
while [ $# -gt 0 ]; do
  case "$1" in
    --jobs|-j) jobs="${2:?--jobs needs a number}"; shift ;;
    --jobs=*) jobs="${1#*=}" ;;
    -h|--help) sed -n '2,13p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
    *) echo "Unknown argument: $1" >&2; exit 2 ;;
  esac
  shift
done

run() { echo "+ $*"; "$@"; }

flags=()
case "$(uname -s)" in
  Darwin) lib=libneutts.dylib; flags+=(-DCMAKE_OSX_DEPLOYMENT_TARGET=13.0) ;;
  MINGW*|MSYS*|CYGWIN*) lib=neutts.dll; flags+=(-T ClangCL) ;;
  *) lib=libneutts.so
     # The C++ runtime inside the library, so it runs on distributions with an older one.
     flags+=("-DCMAKE_SHARED_LINKER_FLAGS=-static-libstdc++ -static-libgcc") ;;
esac

if [ ! -e "$SRC/.git" ]; then
  mkdir -p "$SRC"
  run git -C "$SRC" init -q
  run git -C "$SRC" remote add origin "$REPO"
fi
run git -C "$SRC" fetch --depth 1 origin "$COMMIT"
run git -C "$SRC" checkout --force --detach "$COMMIT"
run git -C "$SRC" submodule update --init --depth 1

build="$SRC/runtime/build-sarphat"
# GGML_NATIVE=OFF: the library must run on other computers than the one that builds it.
run cmake -S "$SRC/runtime" -B "$build" -DCMAKE_BUILD_TYPE=Release "${flags[@]}" \
  -DNEUTTS_SHARED=ON -DNEUTTS_CLI=OFF -DNEUTTS_CHINESE=OFF -DNEUTTS_JAPANESE=OFF -DGGML_NATIVE=OFF \
  -DNEUTTS_TELEMETRY_DEFAULT=-1 -DNEUTTS_TELEMETRY_URL=
run cmake --build "$build" --config Release --target neutts -j "$jobs"

found="$(find "$build" -type f -name "$lib" | head -1)"
if [ -z "$found" ]; then
  echo "$lib not found after build" >&2
  exit 1
fi
# Counted, not `grep -q`: that ends the pipe early, which pipefail would read as "not found".
if [ "$(grep -a -c 'functions/v1/neutts-telemetry' "$found" || true)" != 0 ]; then
  echo "Telemetry address found in $found" >&2
  exit 1
fi

rm -rf "$DEST"
mkdir -p "$DEST/neutts-data"
cp "$found" "$DEST/$lib"
if [ "$(uname -s)" = Darwin ]; then
  strip -x "$DEST/$lib"
  codesign --force --sign - "$DEST/$lib" # ad hoc; releases are signed again by macos_sign.sh
fi
# English only, plus what every language shares.
cp -R "$build/neutts-data/base" "$build/neutts-data/english" "$DEST/neutts-data/"
cp "$SRC/runtime/LICENSE" "$SRC/runtime/THIRD_PARTY_NOTICES.md" "$DEST/"
cp -R "$SRC/runtime/licenses" "$DEST/"
echo "Installed $DEST/$lib"
