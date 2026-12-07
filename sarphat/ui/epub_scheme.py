"""`epub://` URL scheme: serves the open book's files from the zip, sandboxed.

- `epub://book/<zip path>` → a file from the EPUB (images, CSS, fonts).
- `epub://book/__chapter__/<n>.html` → one composed page per chapter: the
  bodies of its spine files in order, scripts removed, resource URLs rewritten
  to absolute `epub://` URLs, plus our stylesheet and the read-along script.
- `epub://app/<name>` → our own assets (reader.js, reader.css, qwebchannel.js).

Nothing else is reachable: remote resources are blocked by the page settings
and the EPUB's own JavaScript is stripped.
"""

from __future__ import annotations

import mimetypes
import posixpath
import re
from html import escape
from pathlib import Path

from PySide6.QtCore import QBuffer, QByteArray, QIODevice
from PySide6.QtWebEngineCore import QWebEngineUrlRequestJob, QWebEngineUrlScheme, QWebEngineUrlSchemeHandler

from ..epub.zip_book import EPUBBook, resolve

SCHEME = b"epub"
WEB_DIR = Path(__file__).parent / "web"


def register_scheme() -> None:
    """Must run before QGuiApplication is created."""
    scheme = QWebEngineUrlScheme(SCHEME)
    scheme.setSyntax(QWebEngineUrlScheme.Syntax.Host)
    scheme.setFlags(
        QWebEngineUrlScheme.Flag.SecureScheme
        | QWebEngineUrlScheme.Flag.LocalAccessAllowed
        | QWebEngineUrlScheme.Flag.CorsEnabled
    )
    QWebEngineUrlScheme.registerScheme(scheme)


_SCRIPT = re.compile(r"<script[\s\S]*?</script\s*>", re.I)
_ON_ATTR = re.compile(r"\s+on[a-z]+\s*=\s*(\"[^\"]*\"|'[^']*')", re.I)
_BODY = re.compile(r"<body([^>]*)>([\s\S]*)</body>", re.I)
_LINK = re.compile(r"<link\b[^>]*>", re.I)
_STYLE = re.compile(r"<style[^>]*>([\s\S]*?)</style>", re.I)
_URL_ATTR = re.compile(r"""(\s(?:src|href|xlink:href|poster)\s*=\s*)(["'])([^"']*)\2""", re.I)
_CSS_URL = re.compile(r"""url\(\s*(["']?)([^)"']+)\1\s*\)""", re.I)


def _absolute(ref: str, base_dir: str) -> str:
    if not ref or ref.startswith(("#", "data:", "epub:")):
        return ref
    if re.match(r"^[a-z][a-z0-9+.-]*:", ref, re.I):
        return "about:blank"  # remote: blocked
    path, _, frag = ref.partition("#")
    full = resolve(path, base_dir)
    return f"epub://book/{full}" + (f"#{frag}" if frag else "")


def rewrite_css(css: str, base_dir: str) -> str:
    return _CSS_URL.sub(lambda m: f'url("{_absolute(m.group(2), base_dir)}")', css)


def compose_chapter(book: EPUBBook, index: int, extra_head: str = "") -> str:
    ch = book.chapters[index]
    heads: list[str] = []
    bodies: list[str] = []
    for file in ch.files:
        raw = book.read_bytes(file)
        if raw is None:
            continue
        html = raw.decode("utf-8", errors="replace")
        base_dir = posixpath.dirname(file)
        for link in _LINK.findall(html):
            if "stylesheet" in link.lower():
                heads.append(_URL_ATTR.sub(lambda m: m.group(1) + m.group(2) + _absolute(m.group(3), base_dir) + m.group(2), link))
        for style in _STYLE.findall(html):
            heads.append(f"<style>{rewrite_css(style, base_dir)}</style>")
        m = _BODY.search(html)
        body = m.group(2) if m else html
        body = _SCRIPT.sub("", body)
        body = _ON_ATTR.sub("", body)
        body = _URL_ATTR.sub(lambda m: m.group(1) + m.group(2) + _absolute(m.group(3), base_dir) + m.group(2), body)
        body = re.sub(r"""(style\s*=\s*")([^"]*)(")""", lambda m: m.group(1) + rewrite_css(m.group(2), base_dir) + m.group(3), body)
        bodies.append(f'<section class="sp-file" data-file="{escape(file)}">{body}</section>')
    return (
        '<!DOCTYPE html><html><head><meta charset="utf-8">'
        '<meta http-equiv="Content-Security-Policy" content="default-src epub: data:; style-src epub: data: \'unsafe-inline\'; '
        'script-src epub://app; img-src epub: data:; font-src epub: data:">'
        f"<title>{escape(ch.title)}</title>"
        + "".join(heads)
        + '<link rel="stylesheet" href="epub://app/reader.css">'
        + extra_head
        + '<script src="epub://app/qwebchannel.js"></script><script src="epub://app/reader.js"></script>'
        + f'</head><body><main id="sp-page">{"".join(bodies)}</main></body></html>'
    )


class EpubSchemeHandler(QWebEngineUrlSchemeHandler):
    def __init__(self, parent=None):
        super().__init__(parent)
        self.book: EPUBBook | None = None
        self._buffers: list[QBuffer] = []

    def set_book(self, book: EPUBBook | None) -> None:
        self.book = book

    def _reply(self, job: QWebEngineUrlRequestJob, data: bytes, mime: str) -> None:
        buf = QBuffer(parent=job)
        buf.setData(QByteArray(data))
        buf.open(QIODevice.OpenModeFlag.ReadOnly)
        job.reply(mime.encode(), buf)

    def requestStarted(self, job: QWebEngineUrlRequestJob) -> None:  # noqa: N802 (Qt API)
        url = job.requestUrl()
        host = url.host()
        path = url.path().lstrip("/")
        if host == "app":
            f = WEB_DIR / path
            if path == "qwebchannel.js":
                from PySide6.QtCore import QFile

                qf = QFile(":/qtwebchannel/qwebchannel.js")
                if qf.open(QIODevice.OpenModeFlag.ReadOnly):
                    self._reply(job, bytes(qf.readAll().data()), "application/javascript")
                    return
            if f.is_file() and f.parent == WEB_DIR:
                self._reply(job, f.read_bytes(), mimetypes.guess_type(f.name)[0] or "application/octet-stream")
                return
            job.fail(QWebEngineUrlRequestJob.Error.UrlNotFound)
            return
        if host != "book" or self.book is None:
            job.fail(QWebEngineUrlRequestJob.Error.UrlNotFound)
            return
        if path.startswith("__chapter__/"):
            try:
                n = int(path.split("/", 1)[1].split(".", 1)[0])
                html = compose_chapter(self.book, n)
            except (ValueError, IndexError):
                job.fail(QWebEngineUrlRequestJob.Error.UrlNotFound)
                return
            self._reply(job, html.encode("utf-8"), "text/html")
            return
        data = self.book.read_bytes(path)
        if data is None:
            job.fail(QWebEngineUrlRequestJob.Error.UrlNotFound)
            return
        mime = mimetypes.guess_type(path)[0] or "application/octet-stream"
        if path.lower().endswith(".css"):
            data = rewrite_css(data.decode("utf-8", "replace"), posixpath.dirname(path)).encode("utf-8")
            mime = "text/css"
        if mime in ("application/xhtml+xml", "text/html"):
            mime = "text/html"  # never execute EPUB pages directly with scripts
            data = _SCRIPT.sub("", data.decode("utf-8", "replace")).encode("utf-8")
        self._reply(job, data, mime)
