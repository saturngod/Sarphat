"""Word boundaries for the splitter.

Uses ICU's word BreakIterator (PyICU, extra `sarphat[icu]`) with Burmese
locale when available, else a Burmese syllable-break regex: each Myanmar
syllable, Latin word or number is one "word". Like NLTokenizer in the Swift
app, only the ends of word-like tokens are returned (not whitespace or
punctuation), as code-point offsets.
"""

from __future__ import annotations

import functools
import os

import regex

# One Myanmar syllable: a base (consonant, independent vowel, digit or other
# Myanmar letter) followed by dependent signs, plus any "killed" consonant
# (consonant + asat, possibly with a dot below) and stacked consonants
# (virama U+1039 + consonant) that belong to it.
_SYLLABLE = regex.compile(
    r"""
    (?:
      [က-ဪဿ၌-၏ၐ-ၕၚ-ၝၡၥၦၮ-ၰၵ-ႁႎ]
      (?:္[က-အ])?
      [ါ-ှၖ-ၙၞ-ၠၢ-ၤၧ-ၭၱ-ၴႂ-ႍႏႚ-ႝ︀-️‌‍]*
      (?:
        [က-အ](?:့)?်[့း]*      # killed final (with optional dot / visarga)
        | ္[က-အ][ါ-ှ]*              # stacked consonant
      )*
    )
    | [၀-၉]+                                       # Myanmar digits
    | [\p{L}\p{M}]+(?:['’][\p{L}]+)*                         # Latin and other words
    | \p{N}+(?:[.,]\p{N}+)*                                  # numbers
    """,
    regex.VERBOSE,
)


def _syllable_ends(text: str) -> set[int]:
    return {m.end() for m in _SYLLABLE.finditer(text)}


@functools.lru_cache(maxsize=1)
def _icu():
    if os.environ.get("SARPHAT_NO_ICU"):
        return None
    try:
        import icu  # type: ignore[import-not-found]
    except ImportError:
        return None
    return icu


def _icu_ends(text: str) -> set[int] | None:
    icu = _icu()
    if icu is None:
        return None
    bi = icu.BreakIterator.createWordInstance(icu.Locale("my"))
    ustr = icu.UnicodeString(text)
    bi.setText(ustr)
    # ICU works in UTF-16 units; map back to code-point offsets.
    utf16_to_cp: dict[int, int] = {}
    u = 0
    for cp, ch in enumerate(text):
        utf16_to_cp[u] = cp
        u += 2 if ord(ch) > 0xFFFF else 1
    utf16_to_cp[u] = len(text)
    ends: set[int] = set()
    for boundary in bi:
        # Rule status 0 (UBRK_WORD_NONE) = spaces / punctuation: not a word.
        if bi.getRuleStatus() != 0 and boundary in utf16_to_cp:
            ends.add(utf16_to_cp[boundary])
    return ends


def word_ends(text: str) -> set[int]:
    """Code-point offsets where a word-like token ends."""
    ends = _icu_ends(text)
    return ends if ends is not None else _syllable_ends(text)


def backend() -> str:
    return "icu" if _icu() is not None else "syllable-regex"
