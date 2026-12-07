"""Design tokens and the five reading themes."""

from __future__ import annotations

ACCENT = "#1F6F78"  # deep teal — old Myanmar manuscript palette

TYPE_SCALE = [12, 13, 15, 18, 22, 28]
SPACING = [4, 8, 12, 16, 24, 32, 48]
RADIUS = {"control": 6, "card": 10, "sheet": 16}

THEMES: dict[str, dict[str, str]] = {
    "light": {
        "bg": "#FFFFFF", "surface": "#F6F7F7", "surface2": "#ECEFEF", "text": "#1B1F1F",
        "textMuted": "#5B6566", "border": "#DCE1E1", "accent": ACCENT, "accentText": "#FFFFFF",
        "highlight": "rgba(31,111,120,0.18)", "highlightBar": ACCENT, "dark": "false",
    },
    "paper": {
        "bg": "#F7F1E3", "surface": "#EFE7D4", "surface2": "#E6DCC4", "text": "#2E261A",
        "textMuted": "#6B5E48", "border": "#D9CCAE", "accent": "#1B5F67", "accentText": "#FFFFFF",
        "highlight": "rgba(27,95,103,0.18)", "highlightBar": "#1B5F67", "dark": "false",
    },
    "dusk": {
        "bg": "#3A3D40", "surface": "#44484B", "surface2": "#4E5255", "text": "#E6E6E3",
        "textMuted": "#B0B3B0", "border": "#5A5E61", "accent": "#5FB3BC", "accentText": "#10282B",
        "highlight": "rgba(95,179,188,0.30)", "highlightBar": "#5FB3BC", "dark": "true",
    },
    "night": {
        "bg": "#1C1F21", "surface": "#25292B", "surface2": "#2E3335", "text": "#DADDDC",
        "textMuted": "#9AA2A3", "border": "#3A4043", "accent": "#5FB3BC", "accentText": "#0E2326",
        "highlight": "rgba(95,179,188,0.30)", "highlightBar": "#5FB3BC", "dark": "true",
    },
    "black": {
        "bg": "#000000", "surface": "#111314", "surface2": "#1B1E1F", "text": "#D6D9D8",
        "textMuted": "#8E9596", "border": "#2A2E30", "accent": "#5FB3BC", "accentText": "#001A1D",
        "highlight": "rgba(95,179,188,0.32)", "highlightBar": "#5FB3BC", "dark": "true",
    },
}

SEMANTIC = {"success": "#2E7D4F", "warning": "#B7791F", "danger": "#C0392B"}

READING_FONTS = [
    "Padauk", "Noto Sans Myanmar", "Noto Serif Myanmar", "Myanmar Text", "Pyidaungsu", "Publisher's font",
]

MARGINS = {"narrow": 24, "normal": 56, "wide": 110}


def resolve_theme(name: str, os_dark: bool) -> str:
    if name in THEMES:
        return name
    return "night" if os_dark else "light"


def palette(name: str, os_dark: bool = False) -> dict[str, str]:
    key = resolve_theme(name, os_dark)
    return {"name": key, **THEMES[key], **SEMANTIC}
