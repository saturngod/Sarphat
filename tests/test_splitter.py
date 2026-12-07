import json

from sarphat.text import splitter
from sarphat.text.splitter import PARAGRAPH_PAUSE, SENTENCE_PAUSE, make_segments, split, split_spans

from .conftest import FIXTURES

# Reviewed by hand: these lines differ from Swift only because NLTokenizer's Burmese
# word boundaries differ from ours (ICU / syllable regex), or because we never break
# right before punctuation. Both outputs are acceptable.
REVIEWED_DIFFERENCES = {7, 10}


def test_matches_swift_golden():
    gold = json.loads((FIXTURES / "splitter_golden_swift.json").read_text(encoding="utf-8"))
    lines = [l for l in (FIXTURES / "splitter_corpus.txt").read_text(encoding="utf-8").split("\n") if l]
    assert len(gold) == len(lines)
    mismatched = {i for i, (line, g) in enumerate(zip(lines, gold)) if split(line) != g}
    assert mismatched <= REVIEWED_DIFFERENCES, [(i, lines[i]) for i in mismatched - REVIEWED_DIFFERENCES]


def test_every_piece_is_within_limit_and_text_preserved():
    lines = [l for l in (FIXTURES / "splitter_corpus.txt").read_text(encoding="utf-8").split("\n") if l]
    for limit in (60, 140, 200):
        for line in lines:
            pieces = split(line, max_characters=limit)
            assert all(len(p) <= limit for p in pieces)
            assert "".join(pieces).replace(" ", "") == line.replace(" ", "")


def test_spans_point_into_text():
    text = "  Hello there. General Kenobi!  "
    stripped = text.strip()
    spans = split_spans(stripped)
    assert [stripped[a:b] for a, b in spans] == ["Hello there.", "General Kenobi!"]


def test_abbreviations():
    assert split("He met Dr. Jones. Then left.") == ["He met Dr. Jones.", "Then left."]
    assert split("It was 5 p.m. Then we ate.") == ["It was 5 p.m.", "Then we ate."]
    assert split("It was 5 p.m. and late.") == ["It was 5 p.m. and late."]


def test_quotative_continues():
    assert split("“ငါ မသွားချင်ဘူး။” လို့ သူက ပြောတယ်။") == ["“ငါ မသွားချင်ဘူး။” လို့ သူက ပြောတယ်။"]


def test_make_segments_pauses_and_offsets():
    text = "မင်္ဂလာပါ။ နေကောင်းလား။\nနောက်တစ်ပိုဒ်။"
    segs = make_segments(text)
    assert [s.paragraph for s in segs] == [0, 0, 1]
    assert [s.pause_after for s in segs] == [SENTENCE_PAUSE, PARAGRAPH_PAUSE, PARAGRAPH_PAUSE]
    paras = splitter.paragraphs_of(text)
    for s in segs:
        assert paras[s.paragraph][s.char_start:s.char_end] == s.text


def test_merge_short_pieces():
    segs = make_segments("ဟုတ်။ ကျွန်တော် သွားမယ်။", merge_below=8)
    assert [s.text for s in segs] == ["ဟုတ်။ ကျွန်တော် သွားမယ်။"]


def test_empty():
    assert split("   \n ") == []
    assert make_segments("") == []
