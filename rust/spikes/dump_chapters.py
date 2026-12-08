"""Phase 0 spike B helper: dump chapter paragraphs + segments for gpui-reader.

    uv run python rust/spikes/dump_chapters.py BOOK.epub|sample OUT_DIR [--max 5]

Writes OUT_DIR/<n>.json, the same payload the Python controller passes to
`sarphat.setSegments`: {"paragraphs": [text], "segments": [[paragraph, start, end]]}
with code-point offsets. `sample` builds a Burmese test EPUB first.
"""

from __future__ import annotations

import argparse
import json
from pathlib import Path

from sarphat.epub.zip_book import EPUBBook
from sarphat.text.splitter import make_segments, paragraphs_of


ROOT = Path(__file__).resolve().parents[2]


def build_sample(path: Path) -> Path:
    """A Burmese EPUB 3: the splitter corpus as one chapter (with inline markup
    crossing segment boundaries), plus the test-suite book's chapters."""
    import sys
    import zipfile
    from html import escape

    sys.path.insert(0, str(ROOT))
    from tests.conftest import build_epub

    build_epub(path, 3)
    lines = (ROOT / "tests/fixtures/splitter_corpus.txt").read_text(encoding="utf-8").splitlines()
    paras = []
    for i, line in enumerate(l for l in lines if l.strip()):
        t = escape(line)
        if i % 3 == 1 and " " in t:  # bold run inside a paragraph
            a, b = t.split(" ", 1)
            t = f"<b>{a}</b> {b}"
        paras.append(f"<p>{t}</p>")
    corpus = ('<html xmlns="http://www.w3.org/1999/xhtml"><head><title>Corpus</title></head><body>'
              "<h1>စာကိုယ် စမ်းသပ်ချက်</h1>" + "".join(paras) + "</body></html>")
    with zipfile.ZipFile(path) as z:
        files = {n: z.read(n) for n in z.namelist()}
    files["OEBPS/content.opf"] = files["OEBPS/content.opf"].replace(
        b'<item id="c1" ', b'<item id="corpus" href="text/corpus.xhtml" media-type="application/xhtml+xml"/><item id="c1" '
    ).replace(b'<spine><itemref idref="c1"/>', b'<spine><itemref idref="corpus"/><itemref idref="c1"/>')
    files["OEBPS/nav.xhtml"] = files["OEBPS/nav.xhtml"].replace(
        b'<nav epub:type="toc"><ol>', '<nav epub:type="toc"><ol><li><a href="text/corpus.xhtml">စာကိုယ်</a></li>'.encode()
    )
    files["OEBPS/text/corpus.xhtml"] = corpus.encode("utf-8")
    with zipfile.ZipFile(path, "w") as z:
        z.writestr("mimetype", files.pop("mimetype"), compress_type=zipfile.ZIP_STORED)
        for n, data in files.items():
            z.writestr(n, data, compress_type=zipfile.ZIP_DEFLATED)
    return path


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("book", help="an .epub, or 'sample' to build a Burmese test book")
    ap.add_argument("out", type=Path)
    ap.add_argument("--max", type=int, default=5)
    a = ap.parse_args()
    a.out.mkdir(parents=True, exist_ok=True)
    a.book = build_sample(a.out / "sample.epub") if a.book == "sample" else Path(a.book)
    book = EPUBBook.open(a.book)
    meta = {"title": book.title, "chapters": []}
    for n, ch in enumerate(book.chapters[: a.max]):
        segs = make_segments(ch.text, max_characters=140)
        payload = {
            "paragraphs": paragraphs_of(ch.text),
            "segments": [[s.paragraph, s.char_start, s.char_end] for s in segs],
        }
        (a.out / f"{n}.json").write_text(json.dumps(payload, ensure_ascii=False), encoding="utf-8")
        meta["chapters"].append({"title": ch.title, "paragraphs": len(payload["paragraphs"]), "segments": len(segs)})
    (a.out / "meta.json").write_text(json.dumps(meta, ensure_ascii=False, indent=2), encoding="utf-8")
    print(json.dumps(meta, ensure_ascii=False, indent=2))


if __name__ == "__main__":
    main()
