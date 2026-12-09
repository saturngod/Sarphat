#!/usr/bin/env bash
# Build the qwentts.cpp `qwen-tts` CLI at the commit Howard's GGUFs were converted
# with, plus Sarphat's resident `sarphat-tts-server` (native/qwentts/, keeps the
# model loaded between segments), and copy both to ./bin/ (bundled into packaged
# builds).
#
#   scripts/build_qwentts.sh [--gpu auto|metal|cuda|vulkan|cpu] [--jobs N] [--icl-patch FILE]
#
# Needs git, CMake and a C++ compiler. On Windows, run it from Git Bash.
set -euo pipefail

REPO="https://github.com/ServeurpersoCom/qwentts.cpp.git"
COMMIT="2edb35f87b709a070b2d5379f77e5c52a1daa585"
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
SRC="$ROOT/vendor/qwentts.cpp"
SERVER_SRC="$ROOT/native/qwentts/sarphat-tts-server.cpp"
TARGETS=(qwen-tts sarphat-tts-server)
CMAKE_MARKER="# --- sarphat-tts-server ---"

case "$(uname -s)" in MINGW*|MSYS*|CYGWIN*) EXT=".exe" ;; *) EXT="" ;; esac

gpu=auto
jobs="$(getconf _NPROCESSORS_ONLN 2>/dev/null || echo 4)"
icl_patch=""
while [ $# -gt 0 ]; do
  case "$1" in
    --gpu) gpu="${2:?--gpu needs a value}"; shift ;;
    --gpu=*) gpu="${1#*=}" ;;
    --jobs|-j) jobs="${2:?--jobs needs a number}"; shift ;;
    --jobs=*) jobs="${1#*=}" ;;
    --icl-patch) icl_patch="$(cd "$(dirname "$2")" && pwd)/$(basename "$2")"; shift ;;
    -h|--help) sed -n '2,9p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
    *) echo "Unknown argument: $1" >&2; exit 2 ;;
  esac
  shift
done

run() { echo "+ $*"; "$@"; }

if [ "$gpu" = auto ]; then
  if [ "$(uname -s)" = Darwin ] && [ "$(uname -m)" = arm64 ]; then gpu=metal
  elif command -v nvcc > /dev/null; then gpu=cuda
  elif command -v glslc > /dev/null || [ -n "${VULKAN_SDK:-}" ]; then gpu=vulkan
  else gpu=cpu
  fi
fi
case "$gpu" in
  metal) gpu_flags=(-DGGML_METAL=ON -DGGML_BLAS=ON) ;;
  cuda) gpu_flags=(-DGGML_CUDA=ON) ;;
  vulkan) gpu_flags=(-DGGML_VULKAN=ON) ;;
  cpu) gpu_flags=(-DGGML_METAL=OFF) ;;
  *) echo "Unknown GPU backend: $gpu" >&2; exit 2 ;;
esac
echo "GPU backend: $gpu"

if [ ! -e "$SRC/.git" ]; then
  mkdir -p "$(dirname "$SRC")"
  run git clone "$REPO" "$SRC"
fi
run git -C "$SRC" fetch --depth 1 origin "$COMMIT"
run git -C "$SRC" checkout --force "$COMMIT"
run git -C "$SRC" submodule update --init --recursive
[ -z "$icl_patch" ] || run git -C "$SRC" apply "$icl_patch"

# Drop the server source into the checkout and register its target.
# `git checkout --force` above resets CMakeLists.txt, so this runs each build.
cp "$SERVER_SRC" "$SRC/tools/"
if ! grep -qF "$CMAKE_MARKER" "$SRC/CMakeLists.txt"; then
  cat >> "$SRC/CMakeLists.txt" <<CMAKE

$CMAKE_MARKER
add_executable(sarphat-tts-server tools/sarphat-tts-server.cpp)
target_link_libraries(sarphat-tts-server PRIVATE qwen-core)
link_ggml_backends(sarphat-tts-server)
CMAKE
fi

build="$SRC/build"
run cmake -S "$SRC" -B "$build" -DCMAKE_BUILD_TYPE=Release -DBUILD_SHARED_LIBS=OFF "${gpu_flags[@]}"
run cmake --build "$build" --config Release --target "${TARGETS[@]}" -j "$jobs"

dest="$ROOT/bin"
mkdir -p "$dest"
for target in "${TARGETS[@]}"; do
  exe="$target$EXT"
  found="$(find "$build" -type f -name "$exe" | head -1)"
  if [ -z "$found" ]; then
    echo "$exe not found after build" >&2
    exit 1
  fi
  cp "$found" "$dest/$exe"
  # Metal shader library / shared libs next to the binary, if the build produced any.
  for extra in "$(dirname "$found")"/*.metallib "$(dirname "$found")"/*.metal \
               "$(dirname "$found")"/*.dll "$(dirname "$found")"/*.dylib "$(dirname "$found")"/*.so; do
    [ -f "$extra" ] && cp "$extra" "$dest/"
  done
  echo "Installed $dest/$exe"
done
