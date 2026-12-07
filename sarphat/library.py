"""Imported EPUBs, copied into app data, with a `library.json` index.

Each book remembers its last chapter, segment and scroll position, reading
progress, bookmarks/highlights and per-chapter export status.
"""

from __future__ import annotations

import shutil
import threading
import time
import uuid
from dataclasses import asdict, dataclass, field, fields
from pathlib import Path

from . import paths
from .epub.zip_book import EPUBBook


@dataclass
class Bookmark:
    chapter: int
    segment: int
    text: str
    note: str = ""
    color: str = ""  # "" = bookmark, else highlight colour (yellow/green/blue/pink)
    created: float = field(default_factory=time.time)


@dataclass
class BookRecord:
    id: str
    title: str
    author: str
    identifier: str = ""
    chapter_titles: list[str] = field(default_factory=list)
    last_chapter: int = 0
    last_segment: int = 0
    last_scroll: float = 0.0
    added: float = field(default_factory=time.time)
    last_opened: float = 0.0
    finished: bool = False
    #: chapter index (as str, JSON keys) → "done" | path of exported MP3
    exported: dict[str, str] = field(default_factory=dict)
    bookmarks: list[Bookmark] = field(default_factory=list)
    #: "skip" | "spell" — how Nara handles English words in this book.
    english_words: str = "spell"
    #: chapter character counts, for progress and time estimates
    chapter_chars: list[int] = field(default_factory=list)

    @property
    def progress(self) -> float:
        total = sum(self.chapter_chars) or 1
        done = sum(self.chapter_chars[: self.last_chapter])
        return 1.0 if self.finished else min(1.0, done / total)

    @classmethod
    def from_json(cls, d: dict) -> "BookRecord":
        known = {f.name for f in fields(cls)}
        data = {k: v for k, v in d.items() if k in known}
        data["bookmarks"] = [Bookmark(**b) for b in d.get("bookmarks", [])]
        return cls(**data)


class Library:
    def __init__(self, directory: Path | None = None):
        self.directory = directory or paths.library_dir()
        self.directory.mkdir(parents=True, exist_ok=True)
        self._lock = threading.RLock()
        self._cache: dict[str, EPUBBook] = {}
        raw = paths.read_json(self.index_path, [])
        self.books: list[BookRecord] = []
        for item in raw if isinstance(raw, list) else []:
            try:
                self.books.append(BookRecord.from_json(item))
            except TypeError:
                continue

    @property
    def index_path(self) -> Path:
        return self.directory / "library.json"

    def file_path(self, book_id: str) -> Path:
        return self.directory / f"{book_id}.epub"

    # ---- queries -----------------------------------------------------------

    def record(self, book_id: str) -> BookRecord | None:
        return next((b for b in self.books if b.id == book_id), None)

    def find_duplicate(self, identifier: str, title: str, author: str) -> BookRecord | None:
        for b in self.books:
            if identifier and b.identifier == identifier:
                return b
            if not identifier and b.title == title and b.author == author:
                return b
        return None

    def recent(self, n: int = 3) -> list[BookRecord]:
        opened = [b for b in self.books if b.last_opened and not b.finished]
        return sorted(opened, key=lambda b: b.last_opened, reverse=True)[:n]

    # ---- mutations ---------------------------------------------------------

    def import_book(self, source: str | Path, allow_duplicate: bool = False) -> BookRecord:
        """Parse, copy into the library and index. Raises EPUBError on bad files.

        A duplicate (same OPF identifier) returns the existing record.
        """
        source = Path(source)
        book = EPUBBook.open(source)
        with self._lock:
            dup = self.find_duplicate(book.identifier, book.title, book.author)
            if dup is not None and not allow_duplicate:
                book.close()
                return dup
            book_id = uuid.uuid4().hex
            dest = self.file_path(book_id)
            shutil.copyfile(source, dest)
            book.close()
            book = EPUBBook.open(dest)
            record = BookRecord(
                id=book_id, title=book.title, author=book.author, identifier=book.identifier,
                chapter_titles=[c.title for c in book.chapters],
                chapter_chars=[len(c.text) for c in book.chapters],
            )
            self._cache[book_id] = book
            self.books.append(record)
            self.save()
            return record

    def book(self, book_id: str) -> EPUBBook:
        with self._lock:
            if book_id in self._cache:
                return self._cache[book_id]
        book = EPUBBook.open(self.file_path(book_id))
        with self._lock:
            self._cache[book_id] = book
        return book

    def update(self, book_id: str, **changes) -> None:
        with self._lock:
            rec = self.record(book_id)
            if rec is None:
                return
            dirty = False
            for k, v in changes.items():
                if getattr(rec, k) != v:
                    setattr(rec, k, v)
                    dirty = True
            if dirty:
                self.save()

    def set_position(self, book_id: str, chapter: int, segment: int = 0, scroll: float | None = None) -> None:
        changes: dict = {"last_chapter": chapter, "last_segment": segment}
        if scroll is not None:
            changes["last_scroll"] = scroll
        self.update(book_id, **changes)

    def mark_opened(self, book_id: str) -> None:
        self.update(book_id, last_opened=time.time())

    def set_exported(self, book_id: str, chapter: int, value: str | None) -> None:
        with self._lock:
            rec = self.record(book_id)
            if rec is None:
                return
            if value is None:
                rec.exported.pop(str(chapter), None)
            else:
                rec.exported[str(chapter)] = value
            self.save()

    def add_bookmark(self, book_id: str, mark: Bookmark) -> None:
        with self._lock:
            rec = self.record(book_id)
            if rec is not None:
                rec.bookmarks.append(mark)
                self.save()

    def remove_bookmark(self, book_id: str, index: int) -> None:
        with self._lock:
            rec = self.record(book_id)
            if rec is not None and 0 <= index < len(rec.bookmarks):
                rec.bookmarks.pop(index)
                self.save()

    def remove(self, book_id: str) -> None:
        with self._lock:
            self.books = [b for b in self.books if b.id != book_id]
            book = self._cache.pop(book_id, None)
            if book is not None:
                book.close()
            try:
                self.file_path(book_id).unlink()
            except OSError:
                pass
            self.save()

    def save(self) -> None:
        with self._lock:
            paths.atomic_write_json(self.index_path, [asdict(b) for b in self.books])
