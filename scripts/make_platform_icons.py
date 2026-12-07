"""Write packaging/icon.ico and packaging/icon.icns from sarphat/ui/assets/icon.png (Qt image writers)."""

from pathlib import Path

from PySide6.QtCore import Qt
from PySide6.QtGui import QGuiApplication, QImage, QImageWriter

ROOT = Path(__file__).resolve().parent.parent
SRC = ROOT / "sarphat" / "ui" / "assets" / "icon.png"
OUT = ROOT / "packaging"

app = QGuiApplication([])
img = QImage(str(SRC))
formats = {bytes(f).decode() for f in QImageWriter.supportedImageFormats()}
for ext, size in (("ico", 256), ("icns", 1024)):
    if ext not in formats:
        print(f"skip {ext}: no Qt image writer on this platform")
        continue
    scaled = img.scaled(size, size, Qt.AspectRatioMode.KeepAspectRatio, Qt.TransformationMode.SmoothTransformation)
    ok = scaled.save(str(OUT / f"icon.{ext}"), ext.upper())
    print(ext, ok)
