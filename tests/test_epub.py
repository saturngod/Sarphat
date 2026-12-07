import pytest

from sarphat.epub.zip_book import EPUBBook, EPUBError, decode_entities, paragraphs_from_html, resolve


@pytest.mark.parametrize("fixture", ["epub3", "epub2"])
def test_chapters_merge_and_titles(fixture, request):
    book = EPUBBook.open(request.getfixturevalue(fixture))
    assert book.title == "စမ်းသပ် Book"
    assert book.author == "ဦးစာရေး"
    assert [c.title for c in book.chapters] == ["အခန်း ပထမ", "Chapter Two"]
    ch1 = book.chapters[0]
    # ch1 b.xhtml is not in the TOC → merged into chapter 1; non-linear notes skipped
    assert ch1.files == ("OEBPS/text/ch1.xhtml", "OEBPS/text/ch1 b.xhtml")
    assert ch1.paragraphs == [
        "အခန်း ၁",
        "မင်္ဂလာပါ။ နေကောင်းလား။",
        "Mr. Smith went to Washington & met Dr. Jones.",
        "Second line here.",
        "ဆက်လက်ဖော်ပြချက်။",
    ]
    assert book.chapters[1].paragraphs == ["Chapter “Two”", "ကျွန်တော်သည် ရန်ကုန်မြို့တွင် နေထိုင်ပါသည်။"]
    cover = book.cover_bytes()
    assert cover is not None and cover[1] == "image/png"


def test_not_a_zip(tmp_path):
    p = tmp_path / "x.epub"
    p.write_bytes(b"nope")
    with pytest.raises(EPUBError):
        EPUBBook.open(p)


def test_helpers():
    assert resolve("../img/a%20b.png", "OEBPS/text") == "OEBPS/img/a b.png"
    assert resolve("./x.html", "") == "x.html"
    assert decode_entities("&amp;&#x1000;&#4096;&bogus;&") == "&ကက&bogus;&"
    assert paragraphs_from_html("<html><head><title>T</title></head><body><p>a\n b</p><li>c</li></body></html>") == ["a b", "c"]
