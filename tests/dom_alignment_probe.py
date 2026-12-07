"""Run by test_dom_alignment.py in a subprocess: load each chapter of an EPUB in an
offscreen Qt WebEngine page, wrap segments with reader.js, and print JSON with,
per chapter, the expected segment texts and the text the page wrapped for each."""

import json
import sys

from PySide6.QtCore import QTimer, QUrl
from PySide6.QtWidgets import QApplication

from sarphat.ui.epub_scheme import register_scheme

register_scheme()
from PySide6.QtWebEngineCore import QWebEngineProfile  # noqa: E402
from PySide6.QtWebEngineWidgets import QWebEngineView  # noqa: E402

from sarphat.epub.zip_book import EPUBBook  # noqa: E402
from sarphat.text.splitter import make_segments, paragraphs_of  # noqa: E402
from sarphat.ui.epub_scheme import EpubSchemeHandler  # noqa: E402

app = QApplication(sys.argv[:1])
book = EPUBBook.open(sys.argv[1])
handler = EpubSchemeHandler(app)
handler.set_book(book)
QWebEngineProfile.defaultProfile().installUrlSchemeHandler(b"epub", handler)
view = QWebEngineView()
view.resize(900, 700)

results = []
chapter = 0

COLLECT = """
(function () {
  var out = {};
  document.querySelectorAll('[data-seg]').forEach(function (s) {
    var n = s.getAttribute('data-seg'); out[n] = (out[n] || '') + s.textContent;
  });
  return JSON.stringify(out);
})()
"""


def load(i: int) -> None:
    view.load(QUrl(f"epub://book/__chapter__/{i}.html"))


def on_loaded(ok: bool) -> None:
    ch = book.chapters[chapter]
    segs = make_segments(ch.text)
    payload = {
        "paragraphs": paragraphs_of(ch.text),
        "segments": [[s.paragraph, s.char_start, s.char_end] for s in segs],
    }
    js = f"window.sarphat.setSegments({json.dumps(json.dumps(payload, ensure_ascii=False))})"
    page = view.page()

    def collected(raw):
        results.append({"ok": ok, "expected": [s.text for s in segs], "wrapped": json.loads(raw or "{}")})
        next_chapter()

    page.runJavaScript(js, 0, lambda _r: page.runJavaScript(COLLECT, 0, collected))


def next_chapter() -> None:
    global chapter
    chapter += 1
    if chapter < len(book.chapters):
        load(chapter)
    else:
        print("RESULT " + json.dumps(results, ensure_ascii=False), flush=True)
        app.quit()


view.loadFinished.connect(on_loaded)
QTimer.singleShot(60_000, lambda: (print("RESULT timeout", flush=True), app.exit(2)))
load(0)
sys.exit(app.exec())
