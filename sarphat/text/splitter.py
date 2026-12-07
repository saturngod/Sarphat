"""Port of the Swift PassageSplitter, plus chapter → segment building.

Splits a passage into one segment per sentence: always breaks after ။,
newlines and other sentence ends. A long sentence breaks at the first clause
mark (၊) or phrase particle after the target length; past the hard limit it
falls back to spaces, then word boundaries.

Lengths are measured in code points but the text is walked by grapheme
cluster, exactly like the Swift version.
"""

from __future__ import annotations

import re
import unicodedata
from dataclasses import dataclass

import regex

from .burmese_words import backend as word_backend
from .burmese_words import word_ends

DEFAULT_MAX_CHARACTERS = 140
#: Past this length, a long sentence breaks at the first clause mark or phrase
#: particle instead of running on to the hard limit.
DEFAULT_TARGET_CHARACTERS = 50

#: Pause after a segment inside a paragraph / at a paragraph end (seconds).
SENTENCE_PAUSE = 1.0 / 6.0
PARAGRAPH_PAUSE = 0.5

_CLOSERS = "”’\"')]】»"
_CLOSE = r"[”’\"'\)\]】»]*"
_SENTENCE_MARK = re.compile(rf"[။]+{_CLOSE}|[.?!]+{_CLOSE}(?=\s|\Z)|\r\n|[\r\n]")
_CLAUSE_MARK = re.compile(rf"[၊,;]+{_CLOSE}")
_QUOTATIVE = re.compile(r"\s*(လို့|ဟု|ဆို)")
_GRAPHEME = regex.compile(r"\X")

PHRASE_PARTICLES = [
    "သောကြောင့်", "သဖြင့်", "သော်လည်း", "သော်", "ကြောင့်", "ပြီးနောက်", "ပြီးလျှင်", "ပြီး",
    "လျှင်", "၍", "ရာတွင်", "ရာ၌", "ရာ", "စဉ်", "အခါ", "တွင်", "၌", "မှာ", "သည်", "ကို",
    "နှင့်", "လည်း", "၏", "မှ", "ဖြင့်", "အတွက်", "ပေမယ့်", "ဆိုရင်", "ရင်", "တော့", "လို့",
]

ATTACHED_PARTICLES = [
    "သည်", "ကို", "၏", "နှင့်", "မှ", "တွင်", "၌", "များ", "ကြောင့်", "လည်း", "၍",
    "ဖြင့်", "သော", "မည်", "ပါ", "တယ်", "မယ်", "ပြီ", "သို့", "အား", "ရဲ့", "မှာ", "နဲ့",
]

NEVER_FINAL = {
    "mr", "mrs", "ms", "dr", "prof", "sr", "jr", "st", "mt", "rev", "hon",
    "gen", "col", "capt", "lt", "sgt", "gov", "pres", "sen", "rep",
    "e.g", "i.e", "cf", "vs", "approx", "no", "nos", "vol", "fig", "figs",
    "p", "pp", "ch", "sec", "dept", "est", "ft", "in", "lb", "oz", "km", "kg",
}

MAYBE_FINAL = {
    "etc", "a.m", "p.m", "inc", "ltd", "co", "corp", "jan", "feb",
    "mar", "apr", "jun", "jul", "aug", "sep", "sept", "oct", "nov", "dec",
}


def _is_space(ch: str) -> bool:
    return ch.isspace() or unicodedata.category(ch) == "Zs"


def _is_punct(ch: str) -> bool:
    return unicodedata.category(ch).startswith("P")


def _ends_with_phrase_particle(prefix: str) -> bool:
    word = prefix[-24:].rstrip()
    return any(word.endswith(p) for p in PHRASE_PARTICLES)


def _starts_with_attached_particle(rest: str) -> bool:
    rest = rest.lstrip()
    for particle in ATTACHED_PARTICLES:
        if not rest.startswith(particle):
            continue
        after = rest[len(particle):len(particle) + 1]
        # Only a whole particle: what follows must be a space, punctuation or the end.
        if not after or _is_space(after) or _is_punct(after) or after in "၊။":
            return True
    return False


def _is_abbreviation(text: str, start: int, end: int) -> bool:
    """True when a "." sentence mark is really the period of an abbreviation or an initial."""
    mark = text[start:end]
    if not mark.startswith(".") or set(mark) != {"."}:
        return False
    i = start
    while i > 0 and text[i - 1].isascii() and (text[i - 1].isalpha() or text[i - 1] == "."):
        i -= 1
    token = text[i:start].lower()
    if not token:
        return False

    j = end
    while j < len(text) and _is_space(text[j]) and text[j] not in "\r\n  \x0b\x0c\x85":
        j += 1
    if j >= len(text) or text[j] in "\r\n  \x0b\x0c\x85":
        next_starts_sentence = True
    else:
        nxt = text[j]
        next_starts_sentence = nxt.isupper() or nxt in "\"“‘'("

    if token in NEVER_FINAL:
        return True
    if token in MAYBE_FINAL:
        return not next_starts_sentence
    is_initial = len(token) == 1 and token != "i"
    # Like Swift's split(separator:), empty pieces are dropped: "u.s." → ["u", "s"].
    is_dotted = "." in token and all(len(part) == 1 for part in token.split(".") if part)
    return is_initial or is_dotted


def split_spans(
    text: str,
    max_characters: int = DEFAULT_MAX_CHARACTERS,
    target_characters: int = DEFAULT_TARGET_CHARACTERS,
) -> list[tuple[int, int]]:
    """Split into segments; returns (start, end) code-point spans into `text`.

    Each span is already trimmed of surrounding whitespace.
    """
    if not text.strip():
        return []

    n = len(text)
    words = word_ends(text)
    sentence_ends: set[int] = set()
    clause_ends: set[int] = set()

    for m in _SENTENCE_MARK.finditer(text):
        end = m.end()
        if _is_abbreviation(text, m.start(), end):
            continue
        ends_in_quote = m.group(0)[-1] in _CLOSERS
        if ends_in_quote and _QUOTATIVE.match(text, end):
            clause_ends.add(end)
        else:
            sentence_ends.add(end)
    for m in _CLAUSE_MARK.finditer(text):
        clause_ends.add(m.end())

    phrase_ends: set[int] = set()
    space_ends: set[int] = set()
    good_word_ends: set[int] = set()
    candidates = set(words)
    candidates.update(i for i, ch in enumerate(text) if _is_space(ch))
    # The syllable fallback marks every syllable as a word, so a particle inside a
    # longer word (မှာ|ကြား) would look like a phrase end. In spaced text, only
    # trust particles that end before a space; unspaced text has nothing better.
    syllables_only = word_backend() != "icu"
    spaced = syllables_only and sum(1 for ch in text if ch == " ") >= 2
    for pos in candidates:
        if pos == n:
            continue
        # Never start a piece with punctuation (e.g. a lone "။").
        if _is_punct(text[pos]) or text[pos] in "၊။":
            continue
        if _starts_with_attached_particle(text[pos:pos + 24]):
            continue
        good_word_ends.add(pos)
        if _is_space(text[pos]) or (pos > 0 and _is_space(text[pos - 1])):
            space_ends.add(pos)
        if _ends_with_phrase_particle(text[max(0, pos - 24):pos]):
            if not spaced or _is_space(text[pos]) or _is_space(text[pos - 1]):
                phrase_ends.add(pos)

    starts = [m.start() for m in _GRAPHEME.finditer(text)]
    count = len(starts)

    def pos_of(k: int) -> int:
        return starts[k] if k < count else n

    spans: list[tuple[int, int]] = []
    start = 0
    while start < count:
        nxt = start
        length = 0
        sentence = clause = phrase = space = word = any_word = start
        while nxt < count:
            char_len = pos_of(nxt + 1) - pos_of(nxt)
            if length + char_len > max_characters:
                break
            length += char_len
            nxt += 1
            end = pos_of(nxt)
            if end in sentence_ends:
                sentence = nxt
            if end in clause_ends:
                clause = nxt
            if end in phrase_ends:
                phrase = nxt
            if end in space_ends:
                space = nxt
            if end in good_word_ends:
                word = nxt
            if end in words:
                any_word = nxt
            if sentence > start:
                break  # never carry past a sentence end
            # Long enough: stop at the first natural pause rather than the last one.
            if length >= target_characters and nxt < count and (clause == nxt or phrase == nxt):
                break
        if nxt == start:
            nxt = start + 1  # a single oversized grapheme

        if sentence > start:
            stop = sentence
        elif nxt == count:
            stop = nxt
        else:
            minimum = start + max(1, (nxt - start) // 3)
            stop = next((b for b in (clause, phrase, space, word) if b >= minimum), None)
            if stop is None:
                stop = next((b for b in (clause, phrase, space, word, any_word) if b > start), nxt)
        a, b = pos_of(start), pos_of(stop)
        while a < b and text[a].isspace():
            a += 1
        while b > a and text[b - 1].isspace():
            b -= 1
        if b > a:
            spans.append((a, b))
        start = stop
    return spans


def split(
    text: str,
    max_characters: int = DEFAULT_MAX_CHARACTERS,
    target_characters: int = DEFAULT_TARGET_CHARACTERS,
) -> list[str]:
    """Same output as Swift `PassageSplitter.split` (modulo word boundaries)."""
    stripped = text.strip()
    return [stripped[a:b] for a, b in split_spans(stripped, max_characters, target_characters)]


@dataclass(frozen=True)
class Segment:
    index: int
    paragraph: int
    text: str
    #: Offsets of the segment inside its paragraph's text.
    char_start: int
    char_end: int
    #: Silence after this segment in seconds (sentence or paragraph pause).
    pause_after: float


def paragraphs_of(text: str) -> list[str]:
    return [p.strip() for p in text.splitlines() if p.strip()]


def make_segments(
    text: str,
    max_characters: int = DEFAULT_MAX_CHARACTERS,
    target_characters: int = DEFAULT_TARGET_CHARACTERS,
    merge_below: int = 0,
) -> list[Segment]:
    """Split by paragraph first so the reader keeps the page layout.

    `merge_below` > 0 joins a piece shorter than that many code points with the
    next piece of the same paragraph when the result still fits `max_characters`
    (gives the model more context for very short sentences).
    """
    result: list[Segment] = []
    for p, paragraph in enumerate(paragraphs_of(text)):
        spans = split_spans(paragraph, max_characters, target_characters)
        if merge_below > 0 and len(spans) > 1:
            merged: list[tuple[int, int]] = []
            for a, b in spans:
                if merged:
                    pa, pb = merged[-1]
                    if (pb - pa < merge_below or b - a < merge_below) and b - pa <= max_characters:
                        merged[-1] = (pa, b)
                        continue
                merged.append((a, b))
            spans = merged
        for k, (a, b) in enumerate(spans):
            last = k == len(spans) - 1
            result.append(
                Segment(
                    index=len(result), paragraph=p, text=paragraph[a:b], char_start=a, char_end=b,
                    pause_after=PARAGRAPH_PAUSE if last else SENTENCE_PAUSE,
                )
            )
    return result
