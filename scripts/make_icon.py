"""Draw the app icon: palm-leaf book (ပေစာ) + sound wave. Writes sarphat/ui/assets/icon.png (1024²)."""
import math
import sys
from pathlib import Path

from PySide6.QtCore import QPointF, QRectF, Qt
from PySide6.QtGui import QColor, QGuiApplication, QImage, QLinearGradient, QPainter, QPainterPath, QPen

app = QGuiApplication(sys.argv)
S = 1024
img = QImage(S, S, QImage.Format.Format_ARGB32)
img.fill(Qt.GlobalColor.transparent)
p = QPainter(img)
p.setRenderHint(QPainter.RenderHint.Antialiasing)
# rounded tile, deep teal
bg = QLinearGradient(0, 0, 0, S)
bg.setColorAt(0, QColor("#27848E"))
bg.setColorAt(1, QColor("#16545B"))
p.setBrush(bg)
p.setPen(Qt.PenStyle.NoPen)
p.drawRoundedRect(QRectF(40, 40, S - 80, S - 80), 220, 220)
# three palm leaves (stacked, slightly fanned)
for k, (dy, rot) in enumerate([(70, -4), (0, 0), (-70, 4)]):
    p.save()
    p.translate(S / 2, S / 2 - 90 + dy)
    p.rotate(rot)
    leaf = QRectF(-330, -52, 660, 104)
    col = [QColor("#E9D3A0"), QColor("#F2E2B8"), QColor("#F8EDD0")][k]
    p.setBrush(col)
    p.setPen(QPen(QColor("#B8955A"), 6))
    p.drawRoundedRect(leaf, 52, 52)
    # binding holes and string
    p.setBrush(QColor("#8A6A3A"))
    p.setPen(Qt.PenStyle.NoPen)
    for x in (-200, 200):
        p.drawEllipse(QPointF(x, 0), 11, 11)
    # incised lines of script
    p.setPen(QPen(QColor("#9C7B47"), 7, Qt.PenStyle.SolidLine, Qt.PenCapStyle.RoundCap))
    for ly in (-22, 0, 22):
        p.drawLine(QPointF(-160, ly), QPointF(160, ly))
    p.restore()
# sound wave
pen = QPen(QColor("#FFFFFF"), 26, Qt.PenStyle.SolidLine, Qt.PenCapStyle.RoundCap)
p.setPen(pen)
p.setBrush(Qt.BrushStyle.NoBrush)
path = QPainterPath()
x0, x1, y = 200, 824, 760
path.moveTo(x0, y)
n = 200
for i in range(n + 1):
    t = i / n
    x = x0 + (x1 - x0) * t
    amp = 70 * math.sin(math.pi * t) ** 1.5
    path.lineTo(x, y + amp * math.sin(t * math.pi * 7))
p.drawPath(path)
p.end()
out = Path(__file__).resolve().parents[1] / "sarphat" / "ui" / "assets" / "icon.png"
out.parent.mkdir(parents=True, exist_ok=True)
img.save(str(out))
print(out)
