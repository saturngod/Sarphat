# PyInstaller spec for Sarphat (one-folder app; a .app bundle on macOS).
#
#   uv run python scripts/build_qwentts.py      # optional: bundles bin/qwen-tts + bin/sarphat-tts-server
#   uv run pyinstaller packaging/sarphat.spec --noconfirm
#
# Output: dist/Sarphat/ (Windows/Linux) or dist/Sarphat.app (macOS).
# Models are NOT bundled; they are downloaded on first run.

import os
import re
import sys
from pathlib import Path

from PyInstaller.utils.hooks import collect_data_files, collect_submodules

ROOT = Path(SPECPATH).resolve().parent
PKG = ROOT / "sarphat"
IS_MAC = sys.platform == "darwin"
IS_WIN = sys.platform == "win32"

# Release builds set these (see .github/workflows/release.yml); local builds use the defaults.
_INIT = (PKG / "__init__.py").read_text(encoding="utf-8")
VERSION = os.environ.get("SARPHAT_VERSION") or re.search(r'__version__\s*=\s*"([^"]+)"', _INIT).group(1)
BUILD = os.environ.get("SARPHAT_BUILD") or re.search(r"__build__\s*=\s*(\d+)", _INIT).group(1)
BUNDLE_ID = os.environ.get("SARPHAT_BUNDLE_ID") or "app.myanmars.sarphat"

datas = [
    (str(PKG / "ui" / "qml"), "sarphat/ui/qml"),
    (str(PKG / "ui" / "web"), "sarphat/ui/web"),
    (str(PKG / "ui" / "fonts"), "sarphat/ui/fonts"),
    (str(PKG / "ui" / "assets"), "sarphat/ui/assets"),
    (str(PKG / "tts" / "nara_frontend" / "lexicon_exceptions.tsv"), "sarphat/tts/nara_frontend"),
    (str(PKG / "tts" / "nara_frontend" / "mined_rules.tsv"), "sarphat/tts/nara_frontend"),
    (str(PKG / "tts" / "nara_frontend" / "LICENSE"), "sarphat/tts/nara_frontend"),
    (str(PKG / "tts" / "nara_frontend" / "NOTICE"), "sarphat/tts/nara_frontend"),
]
datas += [(str(p), "sarphat/i18n") for p in (PKG / "i18n").glob("*.qm")]
datas += collect_data_files("myanmartools")

hiddenimports = collect_submodules("sarphat")

# Howard GGUF: the qwentts.cpp CLI, Sarphat's resident sarphat-tts-server, and any
# shared libraries next to them (everything in bin/).
binaries = []
bin_dir = ROOT / "bin"
if bin_dir.is_dir():
    binaries += [(str(p), "bin") for p in bin_dir.iterdir() if p.is_file()]

excludes = ["tkinter", "matplotlib", "IPython", "pytest"]

# Howard MLX: Apple Silicon only.
if IS_MAC:
    try:
        import mlx  # noqa: F401
        import mlx_audio  # noqa: F401

        from PyInstaller.utils.hooks import collect_all

        for mod in ("mlx", "mlx_audio"):
            d, b, h = collect_all(mod)
            datas += d
            binaries += b
            hiddenimports += h
    except ImportError:
        pass
else:
    excludes += ["mlx", "mlx_audio"]

a = Analysis(
    [str(ROOT / "packaging" / "launcher.py")],
    pathex=[str(ROOT)],
    binaries=binaries,
    datas=datas,
    hiddenimports=hiddenimports,
    excludes=excludes,
    noarchive=False,
)
pyz = PYZ(a.pure)

icon = None
if IS_WIN and (ROOT / "packaging" / "icon.ico").exists():
    icon = str(ROOT / "packaging" / "icon.ico")
elif IS_MAC and (ROOT / "packaging" / "icon.icns").exists():
    icon = str(ROOT / "packaging" / "icon.icns")

exe = EXE(
    pyz,
    a.scripts,
    [],
    exclude_binaries=True,
    name="Sarphat",
    console=False,
    icon=icon,
    target_arch=None,
)
coll = COLLECT(exe, a.binaries, a.datas, name="Sarphat", upx=False)

if IS_MAC:
    app = BUNDLE(
        coll,
        name="Sarphat.app",
        icon=icon,
        bundle_identifier=BUNDLE_ID,
        info_plist={
            "CFBundleShortVersionString": VERSION,
            "CFBundleVersion": BUILD,
            "LSMinimumSystemVersion": "13.0",
            "NSMicrophoneUsageDescription": "Sarphat records a short clip when you add your own voice.",
            "NSHighResolutionCapable": True,
            "CFBundleDocumentTypes": [
                {
                    "CFBundleTypeName": "EPUB book",
                    "CFBundleTypeRole": "Viewer",
                    "LSItemContentTypes": ["org.idpf.epub-container"],
                    "CFBundleTypeExtensions": ["epub"],
                }
            ],
        },
    )
