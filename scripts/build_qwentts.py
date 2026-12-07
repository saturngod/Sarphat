#!/usr/bin/env python3
"""Build the qwentts.cpp `qwen-tts` CLI at the commit Howard's GGUFs were
converted with, plus Sarphat's resident `sarphat-tts-server` (native/qwentts/,
keeps the model loaded between segments), and copy both to ./bin/ (bundled into
packaged builds).

    python scripts/build_qwentts.py [--gpu auto|metal|cuda|vulkan|cpu] [--jobs N]

Needs git, CMake and a C++ compiler.
"""

from __future__ import annotations

import argparse
import os
import platform
import shutil
import subprocess
import sys
from pathlib import Path

REPO = "https://github.com/ServeurpersoCom/qwentts.cpp.git"
COMMIT = "2edb35f87b709a070b2d5379f77e5c52a1daa585"
ROOT = Path(__file__).resolve().parents[1]
SRC = ROOT / "vendor" / "qwentts.cpp"
EXT = ".exe" if sys.platform == "win32" else ""
TARGETS = ["qwen-tts", "sarphat-tts-server"]
SERVER_SRC = ROOT / "native" / "qwentts" / "sarphat-tts-server.cpp"
CMAKE_MARKER = "# --- sarphat-tts-server ---"
CMAKE_BLOCK = f"""
{CMAKE_MARKER}
add_executable(sarphat-tts-server tools/sarphat-tts-server.cpp)
target_link_libraries(sarphat-tts-server PRIVATE qwen-core)
link_ggml_backends(sarphat-tts-server)
"""


def add_server_target() -> None:
    """Drop the server source into the checkout and register its target.
    `git checkout --force` above resets CMakeLists.txt, so this runs each build."""
    shutil.copy2(SERVER_SRC, SRC / "tools" / SERVER_SRC.name)
    cmakelists = SRC / "CMakeLists.txt"
    text = cmakelists.read_text(encoding="utf-8")
    if CMAKE_MARKER not in text:
        cmakelists.write_text(text + CMAKE_BLOCK, encoding="utf-8")


def run(cmd: list[str], **kw) -> None:
    print("+", " ".join(cmd), flush=True)
    subprocess.run(cmd, check=True, **kw)


def gpu_flags(gpu: str) -> list[str]:
    if gpu == "auto":
        if sys.platform == "darwin" and platform.machine() == "arm64":
            gpu = "metal"
        elif shutil.which("nvcc"):
            gpu = "cuda"
        elif shutil.which("glslc") or os.environ.get("VULKAN_SDK"):
            gpu = "vulkan"
        else:
            gpu = "cpu"
    print(f"GPU backend: {gpu}")
    return {
        "metal": ["-DGGML_METAL=ON", "-DGGML_BLAS=ON"],
        "cuda": ["-DGGML_CUDA=ON"],
        "vulkan": ["-DGGML_VULKAN=ON"],
        "cpu": ["-DGGML_METAL=OFF"],
    }[gpu]


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--gpu", default="auto", choices=["auto", "metal", "cuda", "vulkan", "cpu"])
    ap.add_argument("--jobs", type=int, default=os.cpu_count() or 4)
    ap.add_argument("--icl-patch", type=Path, help="optional nonstreaming-icl.patch from the Howard repo")
    args = ap.parse_args()

    if not (SRC / ".git").exists():
        SRC.parent.mkdir(parents=True, exist_ok=True)
        run(["git", "clone", REPO, str(SRC)])
    run(["git", "-C", str(SRC), "fetch", "--depth", "1", "origin", COMMIT])
    run(["git", "-C", str(SRC), "checkout", "--force", COMMIT])
    run(["git", "-C", str(SRC), "submodule", "update", "--init", "--recursive"])
    if args.icl_patch:
        run(["git", "-C", str(SRC), "apply", str(args.icl_patch.resolve())])
    add_server_target()

    build = SRC / "build"
    run(["cmake", "-S", str(SRC), "-B", str(build), "-DCMAKE_BUILD_TYPE=Release", "-DBUILD_SHARED_LIBS=OFF",
         *gpu_flags(args.gpu)])
    run(["cmake", "--build", str(build), "--config", "Release", "--target", *TARGETS, "-j", str(args.jobs)])

    dest = ROOT / "bin"
    dest.mkdir(exist_ok=True)
    for target in TARGETS:
        exe = target + EXT
        found = [p for p in build.rglob(exe) if p.is_file()]
        if not found:
            print(f"{exe} not found after build", file=sys.stderr)
            return 1
        shutil.copy2(found[0], dest / exe)
        # Metal shader library / shared libs next to the binary, if the build produced any.
        for extra in found[0].parent.glob("*"):
            if extra.suffix in (".metallib", ".metal", ".dll", ".dylib", ".so") and extra.is_file():
                shutil.copy2(extra, dest / extra.name)
        print(f"Installed {dest / exe}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
