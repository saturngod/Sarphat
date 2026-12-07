"""Text normalization before splitting: NFC and Zawgyi → Unicode.

Zawgyi detection uses `myanmartools`. Conversion uses ICU's "Zawgyi-my"
transliterator when PyICU is installed (extra `sarphat[icu]`); without it the
text is left as is and `zawgyi_probability` lets the UI warn the user.
"""

from __future__ import annotations

import functools
import unicodedata

ZAWGYI_THRESHOLD = 0.95


@functools.lru_cache(maxsize=1)
def _detector():
    try:
        from myanmartools import ZawgyiDetector
    except ImportError:  # pragma: no cover - dependency missing
        return None
    return ZawgyiDetector()


@functools.lru_cache(maxsize=1)
def _converter():
    try:
        from icu import Transliterator  # type: ignore[import-not-found]
    except ImportError:
        return None
    try:
        return Transliterator.createInstance("Zawgyi-my")
    except Exception:  # pragma: no cover - ICU without the rule
        return None


def has_myanmar(text: str) -> bool:
    return any("က" <= ch <= "႟" for ch in text)


def zawgyi_probability(text: str) -> float:
    det = _detector()
    if det is None or not has_myanmar(text):
        return 0.0
    # Score a sample: the detector is per-string and long chapters are slow.
    return float(det.get_zawgyi_probability(text[:4000]))


def zawgyi_to_unicode(text: str) -> str | None:
    conv = _converter()
    if conv is None:
        return None
    return conv.transliterate(text)


def normalize_text(text: str) -> tuple[str, bool]:
    """NFC-normalize; convert Zawgyi to Unicode when detected and possible.

    Returns the text and whether a Zawgyi conversion happened.
    """
    converted = False
    if has_myanmar(text) and zawgyi_probability(text) >= ZAWGYI_THRESHOLD:
        out = zawgyi_to_unicode(text)
        if out is not None:
            text, converted = out, True
    return unicodedata.normalize("NFC", text), converted
