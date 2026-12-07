import os
import zipfile
from pathlib import Path

import pytest

FIXTURES = Path(__file__).parent / "fixtures"


@pytest.fixture(autouse=True)
def isolated_home(tmp_path, monkeypatch):
    monkeypatch.setenv("SARPHAT_HOME", str(tmp_path / "home"))
    yield tmp_path / "home"


CH1 = """<?xml version="1.0" encoding="utf-8"?>
<html xmlns="http://www.w3.org/1999/xhtml"><head><title>One</title><style>p{color:red}</style></head>
<body><h1>အခန်း ၁</h1>
<p>မင်္ဂလာပါ။ နေကောင်းလား။</p>
<p>Mr. Smith went to
 Washington &amp; met Dr. Jones.<br/>Second line&nbsp;here.</p>
<!-- a comment -->
<p><img src="img/pic.png" alt="x"/></p>
</body></html>"""

CH1B = """<html><body><p>ဆက်လက်ဖော်ပြချက်။</p></body></html>"""

CH2 = """<html><body><h2>Chapter &#8220;Two&#8221;</h2><div>ကျွန်တော်သည် ရန်ကုန်မြို့တွင် နေထိုင်ပါသည်။</div><script>alert(1)</script></body></html>"""

PNG = bytes.fromhex(
    "89504e470d0a1a0a0000000d4948445200000001000000010806000000"
    "1f15c4890000000d49444154789c6360000002000154a24f5d0000000049454e44ae426082"
)


def build_epub(path: Path, version: int = 3, identifier: str = "urn:uuid:test-1") -> Path:
    with zipfile.ZipFile(path, "w") as z:
        z.writestr("mimetype", "application/epub+zip", compress_type=zipfile.ZIP_STORED)
        z.writestr(
            "META-INF/container.xml",
            '<?xml version="1.0"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">'
            '<rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>',
        )
        nav_item = '<item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>' if version == 3 else ""
        ncx_item = '<item id="ncx" href="toc.ncx" media-type="application/x-dtbncx+xml"/>' if version == 2 else ""
        cover_item = (
            '<item id="cover" href="img/cover.png" media-type="image/png" properties="cover-image"/>'
            if version == 3 else '<item id="cover" href="img/cover.png" media-type="image/png"/>'
        )
        cover_meta = '<meta name="cover" content="cover"/>' if version == 2 else ""
        opf = f"""<?xml version="1.0"?>
<package xmlns="http://www.idpf.org/2007/opf" version="{version}.0" unique-identifier="bookid">
<metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
<dc:title>စမ်းသပ် Book</dc:title><dc:creator opf:role="aut">ဦးစာရေး</dc:creator>
<dc:identifier id="bookid">{identifier}</dc:identifier><dc:language>my</dc:language>{cover_meta}
</metadata>
<manifest>{nav_item}{ncx_item}{cover_item}
<item id="c1" href="text/ch1.xhtml" media-type="application/xhtml+xml"/>
<item id="c1b" href="text/ch1%20b.xhtml" media-type="application/xhtml+xml"/>
<item id="c2" href="text/ch2.xhtml" media-type="application/xhtml+xml"/>
<item id="notes" href="text/notes.xhtml" media-type="application/xhtml+xml"/>
<item id="pic" href="text/img/pic.png" media-type="image/png"/>
</manifest>
<spine><itemref idref="c1"/><itemref idref="c1b"/><itemref idref="c2"/><itemref idref="notes" linear="no"/></spine>
</package>"""
        z.writestr("OEBPS/content.opf", opf)
        if version == 3:
            z.writestr(
                "OEBPS/nav.xhtml",
                '<html xmlns:epub="http://www.idpf.org/2007/ops"><body><nav epub:type="landmarks"><a href="text/ch2.xhtml">Land</a></nav>'
                '<nav epub:type="toc"><ol><li><a href="text/ch1.xhtml#top">အခန်း <b>ပထမ</b></a></li>'
                '<li><a href="text/ch2.xhtml">Chapter Two</a></li></ol></nav></body></html>',
            )
        else:
            z.writestr(
                "OEBPS/toc.ncx",
                '<ncx><navMap><navPoint id="a"><navLabel><text>အခန်း ပထမ</text></navLabel><content src="text/ch1.xhtml"/></navPoint>'
                '<navPoint id="b"><navLabel><text>Chapter Two</text></navLabel><content src="text/ch2.xhtml#x"/></navPoint></navMap></ncx>',
            )
        z.writestr("OEBPS/text/ch1.xhtml", CH1)
        z.writestr("OEBPS/text/ch1 b.xhtml", CH1B)
        z.writestr("OEBPS/text/ch2.xhtml", CH2)
        z.writestr("OEBPS/text/notes.xhtml", "<html><body><p>notes</p></body></html>")
        z.writestr("OEBPS/text/img/pic.png", PNG)
        z.writestr("OEBPS/img/cover.png", PNG)
    return path


@pytest.fixture
def epub3(tmp_path):
    return build_epub(tmp_path / "book3.epub", 3)


@pytest.fixture
def epub2(tmp_path):
    return build_epub(tmp_path / "book2.epub", 2, identifier="urn:isbn:2")
