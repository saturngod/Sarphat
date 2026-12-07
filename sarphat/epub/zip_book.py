"""EPUB 2/3 parser, ported from the Swift app's EPUBBook / XMLScan / HTMLText.

container.xml → OPF (metadata, manifest, spine) → table of contents
(nav.xhtml or toc.ncx). Spine files listed in the TOC start a chapter; files
that aren't are appended to the chapter before them. Text is extracted with the
same regex rules as the Swift app so chapter boundaries and paragraphs stay
identical.
"""

from __future__ import annotations

import posixpath
import re
import zipfile
from dataclasses import dataclass, field
from pathlib import Path
from urllib.parse import unquote

from ..text.normalize import normalize_text


class EPUBError(Exception):
    pass


@dataclass(frozen=True)
class Chapter:
    id: int
    title: str
    #: One paragraph per line.
    text: str
    #: Spine files (zip paths) that make up this chapter, in order.
    files: tuple[str, ...] = ()

    @property
    def paragraphs(self) -> list[str]:
        return [p for p in self.text.split("\n") if p]


@dataclass
class EPUBBook:
    path: Path
    title: str
    author: str
    identifier: str
    language: str
    chapters: list[Chapter]
    cover_path: str | None = None  # zip path of the cover image
    opf_path: str = ""
    zawgyi_converted: bool = False
    _zip: zipfile.ZipFile | None = field(default=None, repr=False)

    # ---- loading ---------------------------------------------------------

    @classmethod
    def open(cls, path: str | Path) -> "EPUBBook":
        path = Path(path)
        try:
            zf = zipfile.ZipFile(path)
        except (zipfile.BadZipFile, OSError) as exc:
            raise EPUBError("The file is not a valid EPUB (ZIP) archive.") from exc
        names = {n: n for n in zf.namelist()}
        lower = {n.lower(): n for n in zf.namelist()}

        def read(name: str) -> str | None:
            real = names.get(name) or lower.get(name.lower())
            if real is None:
                return None
            data = zf.read(real)
            try:
                return data.decode("utf-8")
            except UnicodeDecodeError:
                return data.decode("utf-8", errors="replace")

        # 1. Locate the OPF.
        container = read("META-INF/container.xml") or ""
        rootfiles = XMLScan.attributes("rootfile", container)
        opf_path = rootfiles[0].get("full-path") if rootfiles else None
        if not opf_path:
            opf_path = next((n for n in zf.namelist() if n.lower().endswith(".opf")), None)
        if not opf_path:
            raise EPUBError("This EPUB has no readable package (OPF) file.")
        opf = read(opf_path)
        if opf is None:
            raise EPUBError("This EPUB has no readable package (OPF) file.")
        base = posixpath.dirname(opf_path)

        # 2. Metadata, manifest and spine.
        titles = [decode_entities(t) for t in XMLScan.text("title", opf)]
        title = next((t for t in titles if t), path.stem)
        creators = [decode_entities(t) for t in XMLScan.text("creator", opf)]
        author = creators[0] if creators else ""
        idents = [decode_entities(t) for t in XMLScan.text("identifier", opf)]
        identifier = next((i for i in idents if i), "")
        langs = XMLScan.text("language", opf)
        language = langs[0] if langs else ""

        manifest: dict[str, tuple[str, str, str]] = {}
        for item in XMLScan.attributes("item", opf):
            iid, href = item.get("id"), item.get("href")
            if not iid or href is None:
                continue
            manifest[iid] = (resolve(href, base), item.get("media-type", ""), item.get("properties", ""))

        spine: list[str] = []
        for ref in XMLScan.attributes("itemref", opf):
            iid = ref.get("idref")
            item = manifest.get(iid or "")
            if item is None or ref.get("linear") == "no":
                continue
            href, mtype, _ = item
            low = href.lower()
            if "html" in mtype or low.endswith("html") or low.endswith(".htm"):
                spine.append(href)

        # Cover: EPUB 3 properties="cover-image", else EPUB 2 <meta name="cover" content="id">.
        cover = next((h for h, t, p in manifest.values() if "cover-image" in p.split()), None)
        if cover is None:
            for meta in XMLScan.attributes("meta", opf):
                if meta.get("name") == "cover" and meta.get("content") in manifest:
                    href, mtype, _ = manifest[meta["content"]]
                    if mtype.startswith("image/"):
                        cover = href
                    break

        # 3. Table of contents: file → first title pointing into it.
        toc_titles: dict[str, str] = {}

        def add_toc(href: str, raw_title: str, relative_to: str) -> None:
            p = resolve(href.split("#", 1)[0], posixpath.dirname(relative_to))
            clean = decode_entities(raw_title).strip()
            if not p or not clean or p in toc_titles:
                return
            toc_titles[p] = clean

        nav = next((v for v in manifest.values() if "nav" in v[2].split(" ")), None)
        if nav is not None:
            html = read(nav[0])
            if html is not None:
                m = re.search(r"<nav[^>]*toc[^>]*>[\s\S]*?</nav>", html)
                block = m.group(0) if m else html
                for a in re.finditer(r"<a\s[^>]*href\s*=\s*[\"']([^\"']+)[\"'][^>]*>([\s\S]*?)</a>", block):
                    add_toc(a.group(1), strip_tags(a.group(2)), nav[0])
        if not toc_titles:
            ncx = next((v for v in manifest.values() if v[1] == "application/x-dtbncx+xml"), None)
            if ncx is not None:
                xml = read(ncx[0])
                if xml is not None:
                    for m in re.finditer(
                        r"<navPoint[\s\S]*?<text>([\s\S]*?)</text>[\s\S]*?<content[^>]*src\s*=\s*[\"']([^\"']+)[\"']", xml
                    ):
                        add_toc(m.group(2), m.group(1), ncx[0])

        # 4. Build chapters in spine order.
        built: list[list] = []  # [title | None, paragraphs, files]
        for file in spine:
            html = read(file)
            if html is None:
                continue
            paras = paragraphs_from_html(html)
            if file in toc_titles:
                built.append([toc_titles[file], paras, [file]])
            elif not built or not toc_titles:
                built.append([first_heading(html), paras, [file]])
            else:
                built[-1][1] = built[-1][1] + paras
                built[-1][2].append(file)

        zawgyi = False
        chapters: list[Chapter] = []
        for ctitle, paras, files in built:
            if not paras:
                continue
            text = "\n".join(paras)
            text, converted = normalize_text(text)
            zawgyi = zawgyi or converted
            if ctitle is None:
                ctitle = paras[0][:40] if paras else f"Chapter {len(chapters) + 1}"
            ctitle, _ = normalize_text(ctitle)
            chapters.append(Chapter(id=len(chapters), title=ctitle, text=text, files=tuple(files)))
        if not chapters:
            raise EPUBError("No readable text was found in this EPUB.")

        title, _ = normalize_text(title)
        author, _ = normalize_text(author)
        return cls(
            path=path, title=title, author=author, identifier=identifier, language=language,
            chapters=chapters, cover_path=cover, opf_path=opf_path, zawgyi_converted=zawgyi, _zip=zf,
        )

    # ---- resources -------------------------------------------------------

    def read_bytes(self, name: str) -> bytes | None:
        """Raw bytes of a file inside the EPUB (case-insensitive fallback)."""
        zf = self._zip
        if zf is None:
            zf = self._zip = zipfile.ZipFile(self.path)
        try:
            return zf.read(name)
        except KeyError:
            low = name.lower()
            for n in zf.namelist():
                if n.lower() == low:
                    return zf.read(n)
        return None

    def cover_bytes(self) -> tuple[bytes, str] | None:
        if not self.cover_path:
            return None
        data = self.read_bytes(self.cover_path)
        if data is None:
            return None
        mime = "image/png" if self.cover_path.lower().endswith(".png") else "image/jpeg"
        return data, mime

    def close(self) -> None:
        if self._zip is not None:
            self._zip.close()
            self._zip = None


def resolve(href: str, base: str) -> str:
    """Join an href to the directory it is relative to, resolving `..` and percent escapes."""
    decoded = unquote(href)
    parts = [p for p in base.split("/") if p] if base else []
    for part in [p for p in decoded.split("/") if p]:
        if part == ".":
            continue
        if part == "..":
            if parts:
                parts.pop()
        else:
            parts.append(part)
    return "/".join(parts)


# ---- lightweight XML scanning --------------------------------------------


class XMLScan:
    """Regex-based tag scanning, tolerant of namespace prefixes and HTML entities."""

    _ATTR = re.compile(r"([A-Za-z_:][A-Za-z0-9_:.-]*)\s*=\s*(?:\"([^\"]*)\"|'([^']*)')")

    @staticmethod
    def attributes(tag: str, xml: str) -> list[dict[str, str]]:
        pattern = re.compile(rf"<(?:[A-Za-z0-9_-]+:)?{tag}(\s[^>]*)?/?>")
        return [XMLScan.parse_attributes(m.group(1) or "") for m in pattern.finditer(xml)]

    @staticmethod
    def text(tag: str, xml: str) -> list[str]:
        pattern = re.compile(
            rf"<(?:[A-Za-z0-9_-]+:)?{tag}(?:\s[^>]*)?>([\s\S]*?)</(?:[A-Za-z0-9_-]+:)?{tag}>"
        )
        return [strip_tags(m.group(1)).strip() for m in pattern.finditer(xml)]

    @staticmethod
    def parse_attributes(text: str) -> dict[str, str]:
        result: dict[str, str] = {}
        for m in XMLScan._ATTR.finditer(text):
            name = m.group(1)
            if ":" in name:
                name = name.rsplit(":", 1)[1]
            result[name] = m.group(2) if m.group(2) is not None else (m.group(3) or "")
        return result


# ---- HTML to text ---------------------------------------------------------

BLOCK_TAGS = "p|div|h[1-6]|li|tr|blockquote|section|article|header|footer|aside|figure|figcaption|pre|dd|dt|table|ul|ol|hr|title"

_BODY = re.compile(r"<body[^>]*>([\s\S]*)</body>", re.I)
_DROP = re.compile(r"<(script|style|head|svg)[\s\S]*?</\1>", re.I)
_COMMENT = re.compile(r"<!--[\s\S]*?-->")
_SRC_WS = re.compile(r"[\r\n\t]+")
_BR = re.compile(r"<br\s*/?>", re.I)
_BLOCK = re.compile(rf"</?(?:{BLOCK_TAGS})(?:\s[^>]*)?/?>", re.I)
_TAG = re.compile(r"<[^>]+>")
_SPACES = re.compile("[  ​]+")


def paragraphs_from_html(html: str) -> list[str]:
    """Body text as trimmed, non-empty paragraphs (same rules as the Swift app)."""
    s = html
    m = _BODY.search(s)
    if m:
        s = m.group(0)
    s = _DROP.sub(" ", s)
    s = _COMMENT.sub(" ", s)
    s = _SRC_WS.sub(" ", s)
    s = _BR.sub("\n", s)
    s = _BLOCK.sub("\n", s)
    s = strip_tags(s)
    s = decode_entities(s)
    out = []
    for line in s.split("\n"):
        line = _SPACES.sub(" ", line).strip()
        if line:
            out.append(line)
    return out


def first_heading(html: str) -> str | None:
    m = re.search(r"<h[1-3][^>]*>([\s\S]*?)</h[1-3]>", html, re.I)
    if not m:
        return None
    text = re.sub(r"\s+", " ", decode_entities(strip_tags(m.group(1)))).strip()
    return text or None


def strip_tags(s: str) -> str:
    return _TAG.sub("", s)


_NAMED = {
    "amp": "&", "lt": "<", "gt": ">", "quot": '"', "apos": "'", "nbsp": " ",
    "mdash": "—", "ndash": "–", "hellip": "…", "lsquo": "‘", "rsquo": "’",
    "ldquo": "“", "rdquo": "”", "laquo": "«", "raquo": "»", "copy": "©",
    "reg": "®", "trade": "™", "shy": "", "zwnj": "‌", "zwj": "‍",
    "bull": "•", "middot": "·", "deg": "°", "times": "×",
}


def decode_entities(s: str) -> str:
    if "&" not in s:
        return s
    out: list[str] = []
    i, n = 0, len(s)
    while True:
        amp = s.find("&", i)
        if amp < 0:
            out.append(s[i:])
            break
        out.append(s[i:amp])
        after = amp + 1
        semi = s.find(";", after, after + 10)
        repl = None
        if semi >= 0:
            name = s[after:semi]
            try:
                if name[:2] in ("#x", "#X"):
                    repl = chr(int(name[2:], 16))
                elif name.startswith("#"):
                    repl = chr(int(name[1:]))
                else:
                    repl = _NAMED.get(name)
            except (ValueError, OverflowError):
                repl = None
        if repl is not None:
            out.append(repl)
            i = semi + 1
        else:
            out.append("&")
            i = after
        if i >= n:
            break
    return "".join(out)
