"""Re-extract UI strings into sarphat/i18n/*.ts and compile the .qm files.

    uv run python scripts/update_translations.py

New strings appear in the .ts files as "unfinished"; translate them with
Qt Linguist (pyside6-linguist) or by editing the XML, then run this again.
"""

from __future__ import annotations

import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
PKG = ROOT / "sarphat"
LANGUAGES = ["my"]


def main() -> int:
    sources = sorted(str(p) for p in (PKG / "ui" / "qml").glob("*.qml"))
    sources += [str(PKG / "app.py"), str(PKG / "ui" / "controllers.py")]
    for lang in LANGUAGES:
        ts = PKG / "i18n" / f"sarphat_{lang}.ts"
        subprocess.run(["pyside6-lupdate", *sources, "-ts", str(ts)], check=True)
        subprocess.run(["pyside6-lrelease", str(ts), "-qm", str(ts.with_suffix(".qm"))], check=True)
    return 0


if __name__ == "__main__":
    sys.exit(main())
