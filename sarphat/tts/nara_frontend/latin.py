"""Sarphat's own: strip or spell Latin text before Nara's Burmese `phonemize`.

`phonemize` passes Latin letters through as IPA symbols, so they would be
mispronounced. Romanized Burmese names are already phonemes after
`prepare_names`. Short all-caps acronyms (≤ 5 letters) are spelled with Burmese
letter names; any other Latin run is dropped, keeping surrounding punctuation
so pauses stay right.
"""

import re

LETTER_NAMES = {
    "A": "အေ", "B": "ဘီ", "C": "စီ", "D": "ဒီ", "E": "အီး", "F": "အက်ဖ်", "G": "ဂျီ",
    "H": "အိတ်ချ်", "I": "အိုင်", "J": "ဂျေ", "K": "ကေ", "L": "အယ်လ်", "M": "အမ်",
    "N": "အင်န်", "O": "အို", "P": "ပီ", "Q": "ကျူ", "R": "အာ", "S": "အက်စ်",
    "T": "တီ", "U": "ယူ", "V": "ဗွီ", "W": "ဒဗလျူ", "X": "အိတ်ဇ်", "Y": "ဝိုင်", "Z": "ဇက်",
}

_ACRONYM = re.compile(r"(?<![A-Za-z])[A-Z]{2,5}(?![A-Za-z])")
_LATIN_RUN = re.compile(r"[A-Za-z][A-Za-z'’\-.]*")


def spell(acronym: str) -> str:
    return " ".join(LETTER_NAMES[c] for c in acronym)


def strip_latin(text: str, mode: str = "spell") -> str:
    """mode "spell": spell acronyms, drop other Latin; "skip": drop all Latin."""
    if not re.search("[A-Za-z]", text):
        return text
    if mode == "spell":
        text = _ACRONYM.sub(lambda m: " " + spell(m.group(0)) + " ", text)
    text = _LATIN_RUN.sub(" ", text)
    text = re.sub(r"[ \t]{2,}", " ", text)
    return re.sub(r" (?=[!?.,။၊])", "", text).strip()


def has_latin(text: str) -> bool:
    return bool(re.search("[A-Za-z]", text))


_PLACEHOLDER = re.compile("[\ue100-\ue1ff]")


def _protect_names(text: str) -> tuple[str, list[str]]:
    """Swap romanized Burmese names (as `prepare_names` would) for placeholders."""
    from .nara_names import AMBIG, NAME_MAP, _NAMEWORD

    words = list(_NAMEWORD.finditer(text))
    keep: list[int] = []
    for i, m in enumerate(words):
        w = m.group(0).lower()
        if w not in NAME_MAP:
            continue
        if w in AMBIG:
            prev_ok = i > 0 and words[i - 1].group(0).lower() in NAME_MAP and not text[words[i - 1].end():m.start()].strip()
            nxt_ok = i + 1 < len(words) and words[i + 1].group(0).lower() in NAME_MAP and not text[m.end():words[i + 1].start()].strip()
            if not (prev_ok or nxt_ok):
                continue
        keep.append(i)
    phonemes: list[str] = []
    out, last = [], 0
    for i in keep[:255]:
        m = words[i]
        out.append(text[last:m.start()])
        out.append(f" {chr(0xE100 + len(phonemes))} ")
        phonemes.append(NAME_MAP[m.group(0).lower()])
        last = m.end()
    out.append(text[last:])
    return "".join(out), phonemes


def to_phonemes(text: str, mode: str = "spell") -> str:
    """Burmese-only Nara pipeline after number verbalization:
    names → placeholders, strip/spell Latin, `phonemize` each Burmese run, and
    splice the name phonemes back in (so they keep their tone marks)."""
    from .nara_frontend import phonemize

    protected, names = _protect_names(text)
    cleaned = strip_latin(protected, mode)
    parts: list[str] = []
    last = 0
    for m in _PLACEHOLDER.finditer(cleaned):
        chunk = cleaned[last:m.start()]
        if chunk.strip():
            parts.append(phonemize(chunk))
        parts.append(names[ord(m.group(0)) - 0xE100])
        last = m.end()
    tail = cleaned[last:]
    if tail.strip():
        parts.append(phonemize(tail))
    return " ".join(p for p in parts if p)
