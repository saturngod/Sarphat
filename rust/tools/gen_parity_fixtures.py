"""Generate parity fixtures for sarphat-core from the Python implementation.

    uv run python rust/tools/gen_parity_fixtures.py [--extra-epub PATH ...]

Writes into rust/crates/sarphat-core/tests/fixtures/:
  epub3.epub, epub2.epub, sample.epub   test books (same builders as tests/conftest.py)
  epub_*.json                           what EPUBBook.open extracts (metadata, chapters, text, files)
  splitter_syllable.json                split_spans for the corpus at several limits,
                                        with the syllable-regex word backend (no PyICU)
  segments_syllable.json                make_segments for the sample book's chapters
  zawgyi.json                           ZawgyiDetector probabilities for sample strings
  paragraphs_of.json                    paragraphs_of edge cases (Python splitlines)

The Rust tests must reproduce these exactly. `--extra-epub` writes the same
extraction JSON for other books into rust/tools/out/ (git-ignored), for local
checks on books that cannot be committed.
"""

from __future__ import annotations

import argparse
import json
import math
import os
import shutil
import sys
from pathlib import Path

os.environ["SARPHAT_NO_ICU"] = "1"  # syllable-regex word breaks, deterministic everywhere

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT))

from sarphat.epub.zip_book import EPUBBook  # noqa: E402
from sarphat.text import burmese_words, splitter  # noqa: E402
from sarphat.text.normalize import zawgyi_probability  # noqa: E402
from tests.conftest import build_epub  # noqa: E402

OUT = ROOT / "rust/crates/sarphat-core/tests/fixtures"
CORPUS = ROOT / "tests/fixtures/splitter_corpus.txt"


def extraction(path: Path) -> dict:
    b = EPUBBook.open(path)
    return {
        "title": b.title, "author": b.author, "identifier": b.identifier, "language": b.language,
        "cover_path": b.cover_path, "opf_path": b.opf_path, "zawgyi_converted": b.zawgyi_converted,
        "chapters": [{"id": c.id, "title": c.title, "text": c.text, "files": list(c.files)} for c in b.chapters],
    }


def dump(name: str, obj, out: Path = OUT) -> None:
    (out / name).write_text(json.dumps(obj, ensure_ascii=False, indent=1) + "\n", encoding="utf-8")


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--extra-epub", type=Path, nargs="*", default=[])
    a = ap.parse_args()
    assert burmese_words.backend() == "syllable-regex"
    OUT.mkdir(parents=True, exist_ok=True)

    build_epub(OUT / "epub3.epub", 3)
    build_epub(OUT / "epub2.epub", 2, identifier="urn:isbn:2")
    sys.path.insert(0, str(ROOT / "rust/spikes"))
    from dump_chapters import build_sample

    build_sample(OUT / "sample.epub")
    for name in ("epub3", "epub2", "sample"):
        dump(f"epub_{name}.json", extraction(OUT / f"{name}.epub"))

    lines = [l for l in CORPUS.read_text(encoding="utf-8").split("\n") if l]
    extra = [
        "  Hello there. General Kenobi!  ", "He met Dr. Jones. Then left.", "It was 5 p.m. Then we ate.",
        "It was 5 p.m. and late.", "ဟုတ်။ ကျွန်တော် သွားမယ်။", "a.b.c. Next one.", "Wait... what?! \"Yes.\" No.",
        "line one\r\nline two\rline three\nfour", "U.S. policy is set. I agree.", "", "   ",
    ]
    cases = []
    for text in lines + extra:
        for limit, target in ((60, 25), (140, 50), (200, 50)):
            spans = splitter.split_spans(text.strip(), limit, target)
            cases.append({"text": text, "max": limit, "target": target, "spans": [list(s) for s in spans],
                          "split": splitter.split(text, limit, target)})
    dump("splitter_syllable.json", cases)

    sample = EPUBBook.open(OUT / "sample.epub")
    segs = []
    for ch in sample.chapters:
        for merge in (0, 8):
            segs.append({
                "text": ch.text, "merge_below": merge,
                "segments": [[s.index, s.paragraph, s.text, s.char_start, s.char_end, s.pause_after]
                             for s in splitter.make_segments(ch.text, merge_below=merge)],
            })
    dump("segments_syllable.json", segs)

    zaw = ["မင်္ဂလာပါ", "ကျွန်တော်သည် ရန်ကုန်မြို့တွင် နေထိုင်ပါသည်။", "မဂၤလာပါ", "ေနေကာင္းလား",
           "ျမန္မာႏိုင္ငံ", "Hello world", "", "123 abc ၁၂၃", "သူသည် ေက်ာင္းသို႔ သြားသည္။",
           " ​", "ꩠꩡ", "ꧠꧡ"]
    dump("zawgyi.json", [{"text": t, "p": (None if math.isinf(p) else p)}
                         for t in zaw for p in [zawgyi_probability(t) if t else 0.0]])
    # zawgyi_probability() returns 0.0 when there is no Myanmar; also record the raw detector value.
    from myanmartools import ZawgyiDetector

    det = ZawgyiDetector()
    raw = []
    for t in zaw:
        p = det.get_zawgyi_probability(t)
        raw.append({"text": t, "p": None if math.isinf(p) else p})
    dump("zawgyi_raw.json", raw)

    pcases = ["a\nb", "a\r\nb\rc", "a\x0bb\x0cc", "a\x1cb\x1dc\x1ed", "a\x85b c d", " x \n\n y ", ""]
    dump("paragraphs_of.json", [{"text": t, "paragraphs": splitter.paragraphs_of(t)} for t in pcases])

    # library.json / settings.json exactly as Python 0.2.0 writes them.
    import tempfile

    with tempfile.TemporaryDirectory() as home:
        os.environ["SARPHAT_HOME"] = home
        from sarphat import settings as settings_mod
        from sarphat.library import Bookmark, Library

        lib = Library()
        rec = lib.import_book(OUT / "epub3.epub")
        lib.set_position(rec.id, 1, 3, scroll=0.25)
        lib.set_exported(rec.id, 0, "/tmp/x.mp3")
        lib.add_bookmark(rec.id, Bookmark(chapter=1, segment=2, text="မင်္ဂလာ \"hi\"", color="yellow", created=1765180000.123456))
        lib.update(rec.id, added=1765170000.5, last_opened=1765179999.25)
        shutil.copy(lib.index_path, OUT / "library_py.json")
        st = settings_mod.Settings(speed=1.25, measured_rtf={"howard-0.6b/gguf": 0.398, "nara-mini-v1/onnx": 0.05},
                                   window=[10, 20, 900, 700], voices={"nara-mini-v1": "thazin", "howard-0.6b": "male"})
        settings_mod.save(st)
        shutil.copy(Path(home) / "settings.json", OUT / "settings_py.json")
        del os.environ["SARPHAT_HOME"]

    if a.extra_epub:
        out = ROOT / "rust/tools/out"
        out.mkdir(parents=True, exist_ok=True)
        for p in a.extra_epub:
            shutil.copy(p, out / p.name)
            dump(f"{p.stem}.json", extraction(p), out)
            print("wrote", out / f"{p.stem}.json")
    print("fixtures in", OUT)


if __name__ == "__main__":
    main()
