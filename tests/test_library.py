from sarphat.library import Bookmark, Library


def test_import_duplicate_reload_remove(epub3, isolated_home):
    lib = Library()
    rec = lib.import_book(epub3)
    assert rec.chapter_titles == ["အခန်း ပထမ", "Chapter Two"]
    assert lib.import_book(epub3).id == rec.id  # duplicate by identifier
    lib.set_position(rec.id, 1, 3, scroll=0.5)
    lib.set_exported(rec.id, 0, "/tmp/x.mp3")
    lib.add_bookmark(rec.id, Bookmark(chapter=1, segment=2, text="hi", color="yellow"))

    again = Library()
    r2 = again.record(rec.id)
    assert (r2.last_chapter, r2.last_segment, r2.last_scroll) == (1, 3, 0.5)
    assert r2.exported == {"0": "/tmp/x.mp3"}
    assert r2.bookmarks[0].color == "yellow"
    assert 0 < r2.progress < 1
    assert again.book(rec.id).chapters[1].title == "Chapter Two"

    again.remove(rec.id)
    assert Library().books == []
    assert not again.file_path(rec.id).exists()
