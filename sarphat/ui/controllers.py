"""Python ↔ QML: list models and the AppController the QML shell binds to.

Engine, reader, exporter and downloads run on worker threads; their callbacks
are turned into Qt signals, which Qt queues onto the GUI thread.
"""

from __future__ import annotations

import json
import logging
import os
import sys
import threading
import time
import unicodedata
from pathlib import Path

from PySide6.QtCore import (
    Property, QAbstractListModel, QByteArray, QModelIndex, QObject, Qt, QTimer, QUrl, Signal, Slot,
)
from PySide6.QtGui import QDesktopServices, QGuiApplication

from .. import paths
from .. import settings as settings_mod
from ..audio.player import SegmentPlayer
from ..exporter import Exporter, ExportJob, estimate
from ..library import Bookmark, Library
from ..reader import FAILED, READY, ReaderModel
from ..text.splitter import PARAGRAPH_PAUSE
from ..tts import catalog, download
from ..tts.base import Cancelled, Voice, best_backend, user_voices
from ..tts.worker import PRIORITY_PREVIEW, TTSWorker
from . import theme

log = logging.getLogger(__name__)
ASSETS = Path(__file__).parent / "assets"


class DictListModel(QAbstractListModel):
    """A list of dicts exposed to QML; roles are the dict keys."""

    def __init__(self, keys: list[str], parent=None):
        super().__init__(parent)
        self._keys = keys
        self._rows: list[dict] = []

    def roleNames(self):  # noqa: N802
        return {Qt.ItemDataRole.UserRole + i: QByteArray(k.encode()) for i, k in enumerate(self._keys)}

    def rowCount(self, parent=QModelIndex()):  # noqa: N802
        return 0 if parent.isValid() else len(self._rows)

    def data(self, index, role=Qt.ItemDataRole.DisplayRole):
        if not index.isValid() or not (0 <= index.row() < len(self._rows)):
            return None
        k = role - Qt.ItemDataRole.UserRole
        if 0 <= k < len(self._keys):
            return self._rows[index.row()].get(self._keys[k])
        return None

    countChanged = Signal()

    @Property(int, notify=countChanged)
    def count(self):
        return len(self._rows)

    def set_rows(self, rows: list[dict]) -> None:
        if len(rows) == len(self._rows) and rows and all(set(a) == set(b) for a, b in zip(rows, self._rows)):
            changed = [i for i, (a, b) in enumerate(zip(rows, self._rows)) if a != b]
            self._rows = rows
            for i in changed:
                self.dataChanged.emit(self.index(i), self.index(i))
            return
        self.beginResetModel()
        self._rows = rows
        self.endResetModel()
        self.countChanged.emit()

    def update_row(self, i: int, **values) -> None:
        if 0 <= i < len(self._rows):
            self._rows[i].update(values)
            self.dataChanged.emit(self.index(i), self.index(i))

    @Slot(int, result="QVariant")
    def get(self, i):
        return self._rows[i] if 0 <= i < len(self._rows) else {}

    def rows(self) -> list[dict]:
        return self._rows


def _syllable_edge(text: str, i: int, step: int) -> int:
    """Move i off a combining mark so a cut never splits a Burmese syllable
    (vowel signs, asat, medials and stacked consonants after a virama)."""
    import unicodedata

    while 0 < i < len(text) and (unicodedata.category(text[i])[0] == "M" or text[i - 1] == "\u1039"):
        i += step
    return i


def _snippet(para: str, at: int, length: int, before: int = 30, after: int = 50) -> str:
    """Text around a match, cut at a space when one is near, else at a syllable edge."""
    start = max(0, at - before)
    if start > 0:
        space = para.rfind(" ", start - 12, at)
        start = space + 1 if space >= 0 else _syllable_edge(para, start, -1)
    end = min(len(para), at + length + after)
    if end < len(para):
        space = para.find(" ", end - 12, end + 12)
        end = space if space >= 0 else _syllable_edge(para, end, 1)
    return ("…" if start > 0 else "") + para[start:end].strip() + ("…" if end < len(para) else "")


def _fmt(text: str, *args) -> str:
    """Fill Qt-style %1, %2… placeholders (translation-friendly)."""
    for i in range(len(args), 0, -1):
        text = text.replace(f"%{i}", str(args[i - 1]))
    return text


def fmt_duration(seconds: float) -> str:
    seconds = max(0, int(seconds))
    h, rem = divmod(seconds, 3600)
    m, s = divmod(rem, 60)
    return f"{h}:{m:02d}:{s:02d}" if h else f"{m}:{s:02d}"


def fmt_long(seconds: float) -> str:
    seconds = max(0, int(seconds))
    h, m = divmod(seconds // 60, 60)
    from PySide6.QtCore import QCoreApplication

    if h:
        return _fmt(QCoreApplication.translate("fmt", "%1 h %2 min"), h, m)
    return _fmt(QCoreApplication.translate("fmt", "%1 min"), max(1, m) if seconds else 0)


def fmt_bytes(n: float) -> str:
    for unit in ("B", "KB", "MB", "GB"):
        if n < 1000 or unit == "GB":
            return f"{n:.0f} {unit}" if unit in ("B", "KB") else f"{n:.1f} {unit}" if unit == "GB" else f"{n:.0f} {unit}"
        n /= 1000
    return str(n)


def search_key(s: str, ignore_marks: bool) -> str:
    s = unicodedata.normalize("NFC", s).casefold()
    if ignore_marks:
        s = "".join(ch for ch in unicodedata.normalize("NFD", s) if unicodedata.category(ch) not in ("Mn", "Mc"))
    return s


class ReaderBridge(QObject):
    """Registered on the page's QWebChannel as `bridge` (JS → Python)."""

    segmentClickedSig = Signal(int)
    contextMenuSig = Signal(int, int, int, str)
    visibleSig = Signal(int, int)
    scrolledSig = Signal(float)
    userScrolledSig = Signal()
    readySig = Signal()
    keySig = Signal(str, bool, bool)
    alignmentSig = Signal(int, int)
    paintedSig = Signal()

    @Slot(int)
    def segmentClicked(self, n):  # noqa: N802
        self.segmentClickedSig.emit(n)

    @Slot(int, int, int, str)
    def contextMenu(self, n, x, y, selection):  # noqa: N802
        self.contextMenuSig.emit(n, x, y, selection)

    @Slot(int, int)
    def visibleRangeChanged(self, first, last):  # noqa: N802
        self.visibleSig.emit(first, last)

    @Slot(float)
    def scrolled(self, f):
        self.scrolledSig.emit(f)

    @Slot()
    def userScrolled(self):  # noqa: N802
        self.userScrolledSig.emit()

    @Slot()
    def ready(self):
        self.readySig.emit()

    @Slot(str, bool, bool)
    def key(self, k, shift, ctrl):
        self.keySig.emit(k, shift, ctrl)

    @Slot(int, int)
    def alignment(self, matched, total):
        self.alignmentSig.emit(matched, total)

    @Slot()
    def painted(self):
        """The page has drawn a frame at its current size (after a resize)."""
        self.paintedSig.emit()


class AppController(QObject):
    # ---- change signals ------------------------------------------------
    pageChanged = Signal()
    themeChanged = Signal()
    settingsChanged = Signal()
    bookChanged = Signal()
    playbackChanged = Signal()
    progressChanged = Signal()
    modelChanged = Signal()
    exportChanged = Signal()
    errorChanged = Signal()
    toast = Signal(str)
    runJs = Signal(str)
    loadPage = Signal(str)
    openReader = Signal()
    contextMenuRequested = Signal(int, int, int, str)

    # internal cross-thread signals
    _readerEvent = Signal(str)
    _downloadEvent = Signal(str, "QVariant")
    _workerStatus = Signal(str, str)
    _exportEvent = Signal(str)
    _segmentPlaying = Signal()
    _reachedEnd = Signal()

    def __init__(self, scheme_handler=None, parent=None):
        super().__init__(parent)
        self.settings = settings_mod.load()
        self.library = Library()
        self.scheme = scheme_handler
        self.bridge = ReaderBridge(self)
        self.worker = TTSWorker()
        self.player = SegmentPlayer(24000)
        self.preview_player = SegmentPlayer(24000)
        self.reader = ReaderModel(self.worker, self.player)
        self.reader.paragraph_pause = self.settings.paragraph_pause_seconds
        self.player.rate = self.settings.speed
        self.exporter = Exporter(
            self.library, self.worker,
            # Only audible playback holds exports back. The reader keeps generating
            # ahead after a pause, and its requests already outrank export ones in
            # the worker queue, so waiting on that too could stall an export for
            # as long as a whole chapter takes to generate.
            reader_playing=lambda: self.reader.is_playing,
            while_playing=lambda: self.settings.export_while_playing,
            reader_audio=self._reader_audio_for_export,
        )

        self.booksModel = DictListModel(
            ["id", "title", "author", "progress", "coverUrl", "chapterTitle", "lastOpened", "added", "finished",
             "exported", "progressText"], self)
        self.continueModel = DictListModel(["id", "title", "author", "progress", "coverUrl", "chapterTitle"], self)
        self.chaptersModel = DictListModel(["index", "title", "duration", "exportState", "exportProgress", "current"], self)
        self.bookmarksModel = DictListModel(["index", "chapter", "segment", "excerpt", "note", "color", "chapterTitle"], self)
        self.searchModel = DictListModel(["chapter", "paragraph", "snippet", "chapterTitle", "segment"], self)
        self.voicesModel = DictListModel(["id", "name", "kind", "user"], self)
        self.modelsModel = DictListModel(
            ["id", "name", "description", "languages", "license", "speedClass", "measured", "backend", "backends",
             "sizeText", "installed", "available", "reason", "downloading", "progress", "progressText", "groups",
             "groupMode", "installedGroups", "active", "attribution", "diskText"], self)

        self._page = "library"
        self._book_id: str | None = None
        self._chapter = 0
        self._os_dark = False
        self._model_state = "idle"  # idle | loading | ready | error
        self._model_message = ""
        self._error = ""
        self._follow = self.settings.follow_along
        self._show_back = False
        self._visible = (-1, -1)
        self._page_ready = False
        self._pending_segment = 0
        self._pending_scroll: float | None = None
        self._autoplay = False
        self._downloads: dict[str, dict] = {}
        self._sleep_deadline: float | None = None
        self._sleep_end_of_chapter = False
        self._export_job: ExportJob | None = None
        self._library_filter = "all"
        self._library_query = ""
        self._library_sort = "recent"
        self._last_save = 0.0

        # wiring
        self.reader.on_change = lambda what: self._readerEvent.emit(what)
        self.reader.on_reached_end = lambda: self._reachedEnd.emit()
        self.worker.on_status = lambda state, msg: self._workerStatus.emit(state, msg)
        self.exporter.on_change = lambda job: self._exportEvent.emit(job.id)
        self._readerEvent.connect(self._on_reader_event)
        self._downloadEvent.connect(self._on_download_event)
        self._workerStatus.connect(self._on_worker_status)
        self._exportEvent.connect(self._on_export_event)
        self._reachedEnd.connect(self._on_reached_end)
        self.bridge.segmentClickedSig.connect(self.readFrom)
        self.bridge.visibleSig.connect(self._on_visible)
        self.bridge.userScrolledSig.connect(self._on_user_scrolled)
        self.bridge.readySig.connect(self._on_page_ready)
        self.bridge.scrolledSig.connect(self._on_scrolled)
        self.bridge.keySig.connect(self._on_page_key)
        self.bridge.contextMenuSig.connect(self.contextMenuRequested)
        self.bridge.alignmentSig.connect(lambda m, t: log.info("DOM alignment %d/%d paragraphs", m, t))

        self._tick = QTimer(self)
        self._tick.setInterval(250)
        self._tick.timeout.connect(self._on_tick)
        self._tick.start()

        try:
            hints = QGuiApplication.styleHints()
            self._os_dark = hints.colorScheme() == Qt.ColorScheme.Dark
            hints.colorSchemeChanged.connect(self._on_color_scheme)
        except Exception:
            pass

        self._refresh_library()
        self._refresh_models()
        self._select_model(self.settings.model_id, initial=True)

    # ================================================================
    # Properties
    # ================================================================

    @Property(str, notify=pageChanged)
    def page(self):
        return self._page

    @Property("QVariantMap", notify=themeChanged)
    def palette(self):
        return theme.palette(self.settings.theme, self._os_dark)

    @Property("QVariantMap", notify=settingsChanged)
    def prefs(self):
        from dataclasses import asdict

        return asdict(self.settings)

    @Property(QObject, constant=True)
    def books(self):
        return self.booksModel

    @Property(QObject, constant=True)
    def continueBooks(self):  # noqa: N802
        return self.continueModel

    @Property(QObject, constant=True)
    def chapters(self):
        return self.chaptersModel

    @Property(QObject, constant=True)
    def bookmarks(self):
        return self.bookmarksModel

    @Property(QObject, constant=True)
    def searchResults(self):  # noqa: N802
        return self.searchModel

    @Property(QObject, constant=True)
    def voices(self):
        return self.voicesModel

    @Property(QObject, constant=True)
    def models(self):
        return self.modelsModel

    @Property(QObject, constant=True)
    def pageBridge(self):  # noqa: N802
        return self.bridge

    @Property(bool, notify=bookChanged)
    def hasBook(self):  # noqa: N802
        return self._book_id is not None

    @Property(str, notify=bookChanged)
    def bookTitle(self):  # noqa: N802
        rec = self._record()
        return rec.title if rec else ""

    @Property(str, notify=bookChanged)
    def bookAuthor(self):  # noqa: N802
        rec = self._record()
        return rec.author if rec else ""

    @Property(str, notify=bookChanged)
    def coverUrl(self):  # noqa: N802
        return self._cover_url(self._book_id) if self._book_id else ""

    @Property(int, notify=bookChanged)
    def chapterIndex(self):  # noqa: N802
        return self._chapter

    @Property(int, notify=bookChanged)
    def chapterCount(self):  # noqa: N802
        rec = self._record()
        return len(rec.chapter_titles) if rec else 0

    @Property(str, notify=bookChanged)
    def chapterTitle(self):  # noqa: N802
        rec = self._record()
        return rec.chapter_titles[self._chapter] if rec and self._chapter < len(rec.chapter_titles) else ""

    @Property("QVariantList", notify=bookChanged)
    def chapterTicks(self):  # noqa: N802
        rec = self._record()
        if not rec or not rec.chapter_chars:
            return []
        total = sum(rec.chapter_chars) or 1
        acc, out = 0, []
        for c, title in zip(rec.chapter_chars, rec.chapter_titles):
            out.append({"pos": acc / total, "title": title})
            acc += c
        return out

    @Property(str, notify=playbackChanged)
    def playState(self):  # noqa: N802
        if self._model_state == "loading":
            return "loading"
        if self.reader.error and not self.reader.is_playing and not self.reader.is_generating:
            return "error"
        if self.reader.is_buffering:
            return "buffering"
        if self.player.is_active:
            return "paused" if self.player.is_paused else "playing"
        if self.reader.is_generating and self.reader._follow_from is not None:
            return "buffering"
        return "idle"

    @Property(bool, notify=playbackChanged)
    def audioActive(self):  # noqa: N802
        return self.playState != "idle" or self.reader.playing_index is not None

    @Property(str, notify=playbackChanged)
    def statusText(self):  # noqa: N802
        s = self.playState
        if s == "loading":
            return self._model_message or self.tr("Loading…")
        if s == "buffering":
            return self.tr("Preparing audio…")
        if s == "error":
            return self.reader.error
        return ""

    @Property(int, notify=playbackChanged)
    def currentSegment(self):  # noqa: N802
        i = self.reader.playing_index
        return -1 if i is None else i

    @Property(str, notify=playbackChanged)
    def currentSentence(self):  # noqa: N802
        i = self.reader.playing_index
        if i is None or i >= len(self.reader.segments):
            return ""
        return self.reader.segments[i].text

    @Property(float, notify=progressChanged)
    def elapsed(self):
        return self._elapsed_total()[0]

    @Property(float, notify=progressChanged)
    def duration(self):
        return self._elapsed_total()[1]

    @Property(str, notify=progressChanged)
    def elapsedText(self):  # noqa: N802
        e, t = self._elapsed_total()
        return fmt_duration(e)

    @Property(str, notify=progressChanged)
    def remainingText(self):  # noqa: N802
        e, t = self._elapsed_total()
        return "-" + fmt_duration(t - e)

    @Property(float, notify=progressChanged)
    def playedFraction(self):  # noqa: N802
        e, t = self._elapsed_total()
        return e / t if t else 0.0

    @Property(float, notify=progressChanged)
    def bufferedFraction(self):  # noqa: N802
        segs = self.reader.segments
        if not segs:
            return 0.0
        spc = self.reader.seconds_per_char()
        total = sum(s.seconds if s.state == READY else len(s.text) * spc for s in segs) or 1
        start = self.reader.playing_index or 0
        k, acc = 0, 0.0
        for s in segs:
            if k >= start and s.state not in (READY, FAILED):
                break
            acc += s.seconds if s.state == READY else len(s.text) * spc
            k += 1
        return min(1.0, acc / total)

    @Property(str, notify=progressChanged)
    def chapterProgressText(self):  # noqa: N802
        rec = self._record()
        if not rec:
            return ""
        e, t = self._elapsed_total()
        left = max(0.0, t - e) / max(0.1, self.player.rate)
        return _fmt(self.tr("Chapter %1 of %2 · %3 left in chapter"), self._chapter + 1, len(rec.chapter_titles), fmt_long(left))

    @Property(float, notify=progressChanged)
    def bookFraction(self):  # noqa: N802
        rec = self._record()
        if not rec or not rec.chapter_chars:
            return 0.0
        total = sum(rec.chapter_chars) or 1
        before = sum(rec.chapter_chars[: self._chapter])
        e, t = self._elapsed_total()
        within = (e / t if t else self._scroll_fraction) * rec.chapter_chars[self._chapter]
        return min(1.0, (before + within) / total)

    _scroll_fraction = 0.0

    @Property(float, notify=playbackChanged)
    def speed(self):
        return self.player.rate

    @Property(bool, notify=playbackChanged)
    def followAlong(self):  # noqa: N802
        return self._follow

    @Property(bool, notify=playbackChanged)
    def showBackToReading(self):  # noqa: N802
        return self._show_back

    @Property(str, notify=playbackChanged)
    def sleepText(self):  # noqa: N802
        if self._sleep_end_of_chapter:
            return self.tr("End of chapter")
        if self._sleep_deadline:
            return fmt_duration(self._sleep_deadline - time.monotonic())
        return ""

    @Property(str, notify=modelChanged)
    def modelId(self):  # noqa: N802
        return self.settings.model_id

    @Property(str, notify=modelChanged)
    def modelName(self):  # noqa: N802
        return catalog.get(self.settings.model_id).display_name

    @Property(str, notify=modelChanged)
    def modelState(self):  # noqa: N802
        return self._model_state

    @Property(str, notify=modelChanged)
    def modelMessage(self):  # noqa: N802
        return self._model_message

    @Property(str, notify=modelChanged)
    def voiceId(self):  # noqa: N802
        return self.settings.voice_for(self.settings.model_id)

    @Property(str, notify=modelChanged)
    def voiceName(self):  # noqa: N802
        v = self._voice()
        return v.name if v else "—"

    @Property(bool, notify=modelChanged)
    def anyModelInstalled(self):  # noqa: N802
        return any(download.installed_backends(m) for m in catalog.MODELS.values())

    @Property(str, notify=modelChanged)
    def recommendedModel(self):  # noqa: N802
        return catalog.recommended_model()

    @Property(str, notify=modelChanged)
    def diskUsageText(self):  # noqa: N802
        return fmt_bytes(download.disk_usage())

    @Property(bool, notify=exportChanged)
    def exportActive(self):  # noqa: N802
        return bool(self.exporter.active_jobs())

    @Property(bool, notify=exportChanged)
    def exportPaused(self):  # noqa: N802
        return self.exporter.paused

    @Property(float, notify=exportChanged)
    def exportProgress(self):  # noqa: N802
        j = self._export_job
        return j.progress if j else 0.0

    @Property(str, notify=exportChanged)
    def exportText(self):  # noqa: N802
        j = self._export_job
        if not j:
            return ""
        eta = j.eta_seconds
        base = _fmt(self.tr("%1/%2 chapters"), j.done_count, len(j.chapters))
        if j.status == "failed":
            return _fmt(self.tr("Export failed: %1"), j.error)
        if j.status == "done":
            return _fmt(self.tr("Export finished · %1"), base)
        if j.waiting_for_reader:
            return _fmt(self.tr("Waiting while you listen · %1"), base)
        return base + (_fmt(self.tr(" · %1 left"), fmt_long(eta)) if eta else "")

    @Property(str, notify=errorChanged)
    def error(self):
        return self._error

    @Property(str, constant=True)
    def appVersion(self):  # noqa: N802
        from .. import __version__

        return __version__

    @Property(str, constant=True)
    def attributions(self):
        return "\n\n".join(m.attribution for m in catalog.MODELS.values())

    @Property(str, constant=True)
    def assetsUrl(self):  # noqa: N802
        return QUrl.fromLocalFile(str(ASSETS)).toString()

    # ================================================================
    # Library
    # ================================================================

    def _record(self, book_id: str | None = None):
        return self.library.record(book_id or self._book_id) if (book_id or self._book_id) else None

    def _cover_url(self, book_id: str) -> str:
        cover = paths.cache_dir() / "covers" / f"{book_id}.img"
        if not cover.exists():
            try:
                data = self.library.book(book_id).cover_bytes()
            except Exception:
                data = None
            if not data:
                return ""
            cover.parent.mkdir(parents=True, exist_ok=True)
            cover.write_bytes(data[0])
        return QUrl.fromLocalFile(str(cover)).toString()

    def _refresh_library(self) -> None:
        rows = []
        q = search_key(self._library_query, True)
        for b in self.library.books:
            if q and q not in search_key(b.title + " " + b.author, True):
                continue
            if self._library_filter == "reading" and (b.finished or not b.last_opened):
                continue
            if self._library_filter == "finished" and not b.finished:
                continue
            if self._library_filter == "exported" and not b.exported:
                continue
            rows.append({
                "id": b.id, "title": b.title, "author": b.author, "progress": b.progress,
                "coverUrl": self._cover_url(b.id),
                "chapterTitle": b.chapter_titles[b.last_chapter] if b.last_chapter < len(b.chapter_titles) else "",
                "lastOpened": b.last_opened, "added": b.added, "finished": b.finished,
                "exported": bool(b.exported), "progressText": f"{int(b.progress * 100)}%",
            })
        key = {
            "recent": lambda r: -(r["lastOpened"] or r["added"]),
            "title": lambda r: r["title"].casefold(),
            "author": lambda r: r["author"].casefold(),
            "added": lambda r: -r["added"],
        }.get(self._library_sort, lambda r: 0)
        rows.sort(key=key)
        self.booksModel.set_rows(rows)
        self.continueModel.set_rows([
            {"id": b.id, "title": b.title, "author": b.author, "progress": b.progress,
             "coverUrl": self._cover_url(b.id),
             "chapterTitle": b.chapter_titles[b.last_chapter] if b.last_chapter < len(b.chapter_titles) else ""}
            for b in self.library.recent(3)
        ])

    @Slot(str, str, str)
    def setLibraryView(self, query, filt, sort):  # noqa: N802
        self._library_query, self._library_filter, self._library_sort = query, filt or "all", sort or "recent"
        self._refresh_library()

    @Slot("QVariantList")
    def importBooks(self, urls):  # noqa: N802
        files = []
        for u in urls:
            url = QUrl(u) if isinstance(u, str) else u
            path = url.toLocalFile() if isinstance(url, QUrl) and url.isLocalFile() else str(u)
            if path.lower().endswith(".epub"):
                files.append(path)
        if not files:
            self._set_error(self.tr("Only EPUB files can be added."))
            return

        def work():
            added = 0
            for f in files:
                try:
                    self.library.import_book(f)
                    added += 1
                except Exception as exc:
                    self._downloadEvent.emit("import-error", f"Couldn't open {Path(f).name}: {exc}")
            self._downloadEvent.emit("import-done", added)

        threading.Thread(target=work, daemon=True).start()

    @Slot(str)
    def removeBook(self, book_id):  # noqa: N802
        if book_id == self._book_id:
            self.closeBook()
        self.library.remove(book_id)
        self._refresh_library()

    @Slot(str, bool)
    def markFinished(self, book_id, finished):  # noqa: N802
        self.library.update(book_id, finished=finished)
        self._refresh_library()

    @Slot(str)
    def showExportFolder(self, book_id=""):  # noqa: N802
        rec = self._record(book_id or None)
        folder = Path(self.settings.export_folder or paths.default_export_dir())
        if rec:
            from ..audio.export import safe_file_name

            sub = folder / safe_file_name(rec.title)
            folder = sub if sub.exists() else folder
        folder.mkdir(parents=True, exist_ok=True)
        QDesktopServices.openUrl(QUrl.fromLocalFile(str(folder)))

    @Slot()
    def openModelsFolder(self):  # noqa: N802
        QDesktopServices.openUrl(QUrl.fromLocalFile(str(paths.models_dir())))

    # ================================================================
    # Book / chapter
    # ================================================================

    @Slot(str)
    def openBook(self, book_id, autoplay=False):  # noqa: N802
        rec = self._record(book_id)
        if rec is None:
            return
        try:
            book = self.library.book(book_id)
        except Exception as exc:
            self._set_error(_fmt(self.tr("Couldn't open the book: %1"), exc))
            return
        self._save_position()
        self.reader.stop_all()
        self._book_id = book_id
        if self.scheme is not None:
            self.scheme.set_book(book)
        self.library.mark_opened(book_id)
        self._set_page("reader")
        self._open_chapter(min(rec.last_chapter, len(book.chapters) - 1), rec.last_segment,
                           scroll=rec.last_scroll, autoplay=autoplay)
        self._refresh_bookmarks()
        self.bookChanged.emit()
        self.openReader.emit()

    @Slot(str)
    def resumeListening(self, book_id):  # noqa: N802
        self.openBook(book_id, autoplay=True)

    @Slot()
    def closeBook(self):  # noqa: N802
        self._save_position()
        self.reader.close()
        self._book_id = None
        self._set_page("library")
        self._refresh_library()
        self.bookChanged.emit()
        self.playbackChanged.emit()

    @Slot(int)
    def openChapter(self, n):  # noqa: N802
        was_playing = self.reader.is_playing or self.reader.is_generating
        self._save_position()
        self._open_chapter(n, 0, scroll=0.0, autoplay=was_playing)

    @Slot(int)
    def nextChapter(self, delta):  # noqa: N802
        rec = self._record()
        if rec:
            n = self._chapter + delta
            if 0 <= n < len(rec.chapter_titles):
                self.openChapter(n)

    def _open_chapter(self, n: int, segment: int = 0, scroll: float | None = None, autoplay: bool = False) -> None:
        book = self.library.book(self._book_id)
        n = max(0, min(n, len(book.chapters) - 1))
        self._chapter = n
        self.reader.open(book.chapters[n].text, f"{self._book_id}#{n}", self.settings.model_id)
        self.reader.voice = self._voice()
        self._pending_segment = min(segment, max(0, len(self.reader.segments) - 1))
        self._pending_scroll = scroll
        self._autoplay = autoplay
        self._page_ready = False
        self._show_back = False
        self.library.set_position(self._book_id, n, self._pending_segment)
        self.loadPage.emit(f"epub://book/__chapter__/{n}.html?v={int(time.time() * 1000)}")
        self._refresh_chapters()
        self.bookChanged.emit()
        self.playbackChanged.emit()
        self.progressChanged.emit()

    def _on_page_ready(self) -> None:
        self._page_ready = True
        segs = self.reader.segments
        paras = {}
        for s in segs:
            paras.setdefault(s.seg.paragraph, None)
        from ..text.splitter import paragraphs_of

        book = self.library.book(self._book_id)
        payload = {
            "paragraphs": paragraphs_of(book.chapters[self._chapter].text),
            "segments": [[s.seg.paragraph, s.seg.char_start, s.seg.char_end] for s in segs],
        }
        self._apply_theme_js()
        self.runJs.emit(f"sarphat.setSegments({json.dumps(json.dumps(payload, ensure_ascii=False))})")
        self._apply_highlights_js()
        if self._pending_scroll:
            self.runJs.emit(f"sarphat.setScroll({float(self._pending_scroll)})")
        elif self._pending_segment:
            self.runJs.emit(f"sarphat.scrollTo({self._pending_segment}, false)")
        if self.reader.playing_index is not None:
            self.runJs.emit(f"sarphat.setCurrent({self.reader.playing_index})")
        if self._autoplay:
            self._autoplay = False
            self.readFrom(self._pending_segment)

    def _save_position(self) -> None:
        if self._book_id is None:
            return
        seg = self.reader.playing_index if self.reader.playing_index is not None else self._pending_segment
        self.library.set_position(self._book_id, self._chapter, seg or 0, self._scroll_fraction)

    # ================================================================
    # Playback
    # ================================================================

    def _voice(self) -> Voice | None:
        vid = self.settings.voice_for(self.settings.model_id)
        voices = [Voice(r["id"], r["name"], r["kind"]) for r in self.voicesModel.rows()]
        engine_voices = self._engine_voices()
        pool = engine_voices or voices
        return next((v for v in pool if v.id == vid), pool[0] if pool else None)

    _engine_voice_cache: list[Voice] = []

    def _engine_voices(self) -> list[Voice]:
        return self._engine_voice_cache

    @Slot(int)
    def readFrom(self, n):  # noqa: N802
        if not self._ensure_model_ready():
            return
        self.reader.voice = self._voice()
        if self.reader.voice is None:
            self._set_error(self.tr("No voice is installed for this model."))
            return
        self._follow = True
        self._show_back = False
        self.reader.start_reading(int(n))
        self.playbackChanged.emit()

    def _ensure_model_ready(self) -> bool:
        if not download.installed_backends(self.settings.model_id):
            self._set_error(_fmt(self.tr("%1 isn't downloaded yet — open Voices & Models."), catalog.get(self.settings.model_id).display_name))
            return False
        return True

    @Slot()
    def playPause(self):  # noqa: N802
        if not self.reader.segments:
            return
        if not self.player.is_active and not self.reader.is_generating:
            first = self._visible[0] if self._visible[0] >= 0 and self.reader.playing_index is None else self.reader.resume_index()
            if self.reader.playing_index is None and self._pending_segment and self._visible[0] < 0:
                first = self._pending_segment
            self.readFrom(first)
            return
        self.reader.toggle_pause()
        self.playbackChanged.emit()

    @Slot()
    def stop(self):
        self.reader.stop_all()
        self.playbackChanged.emit()

    @Slot()
    def nextSentence(self):  # noqa: N802
        self.reader.next()

    @Slot()
    def prevSentence(self):  # noqa: N802
        self.reader.previous()

    @Slot(int)
    def nextParagraph(self, delta):  # noqa: N802
        self.reader.next_paragraph(delta)

    @Slot(float)
    def skip(self, seconds):
        self.reader.skip_seconds(seconds)

    @Slot(float)
    def setSpeed(self, value):  # noqa: N802
        value = round(max(0.5, min(3.0, float(value))) / 0.05) * 0.05
        self.reader.rate = value
        self.settings.speed = value
        self._save_settings()
        self.playbackChanged.emit()

    @Slot()
    def cycleSpeed(self):  # noqa: N802
        steps = [0.75, 1.0, 1.25, 1.5, 2.0]
        cur = self.player.rate
        nxt = next((s for s in steps if s > cur + 1e-3), steps[0])
        self.setSpeed(nxt)

    @Slot(float)
    def nudgeSpeed(self, delta):  # noqa: N802
        self.setSpeed(self.player.rate + delta)

    @Slot()
    def toggleFollow(self):  # noqa: N802
        self._follow = not self._follow
        self.settings.follow_along = self._follow
        self._save_settings()
        if self._follow:
            self.backToReading()
        self.playbackChanged.emit()

    @Slot()
    def backToReading(self):  # noqa: N802
        self._show_back = False
        self._follow = True
        if self.reader.playing_index is not None:
            self.runJs.emit(f"sarphat.scrollTo({self.reader.playing_index}, true)")
        self.playbackChanged.emit()

    @Slot(int)
    def setSleepTimer(self, minutes):  # noqa: N802
        """0 = off, -1 = end of chapter, else minutes."""
        self._sleep_end_of_chapter = minutes == -1
        self._sleep_deadline = time.monotonic() + minutes * 60 if minutes > 0 else None
        self.playbackChanged.emit()

    @Slot(int)
    def turnPage(self, delta):  # noqa: N802
        self.runJs.emit(f"sarphat.turnPage({int(delta)})")

    def _on_reader_event(self, what: str) -> None:
        if what == "playing":
            i = self.reader.playing_index
            self.runJs.emit(f"sarphat.setCurrent({-1 if i is None else i})")
            if i is not None and self._follow:
                self.runJs.emit(f"sarphat.scrollTo({i}, true)")
            if i is not None and self._book_id:
                self.library.set_position(self._book_id, self._chapter, i)
            self._update_media_info()
        if what == "segment":
            self._record_rtf()
        self.playbackChanged.emit()
        self.progressChanged.emit()

    def _on_reached_end(self) -> None:
        if self._sleep_end_of_chapter:
            self._sleep_end_of_chapter = False
            self.playbackChanged.emit()
            return
        rec = self._record()
        if rec and self._chapter + 1 < len(rec.chapter_titles):
            self._save_position()
            self._open_chapter(self._chapter + 1, 0, 0.0, autoplay=True)
        elif rec:
            self.library.update(rec.id, finished=True)
            self.toast.emit(self.tr("Finished the book."))

    def _on_visible(self, first: int, last: int) -> None:
        self._visible = (first, last)
        i = self.reader.playing_index
        if i is not None and first >= 0 and not (first <= i <= last) and not self._follow:
            self._show_back = True
            self.playbackChanged.emit()

    def _on_user_scrolled(self) -> None:
        if self.reader.playing_index is not None and self._follow and self.player.is_active:
            self._follow = False  # user scrolled away: pause follow-along
            self._show_back = True
            self.playbackChanged.emit()

    def _on_scrolled(self, f: float) -> None:
        self._scroll_fraction = f
        self.progressChanged.emit()
        if time.monotonic() - self._last_save > 3 and self._book_id:
            self._last_save = time.monotonic()
            self._save_position()

    def _on_page_key(self, key: str, shift: bool, ctrl: bool) -> None:
        # Keys typed while the web page has focus (QML shortcuts don't see them).
        if key == " ":
            self.playPause()
        elif key == "ArrowRight":
            self.nextChapter(1) if ctrl else self.nextParagraph(1) if shift else self.nextSentence()
        elif key == "ArrowLeft":
            self.nextChapter(-1) if ctrl else self.nextParagraph(-1) if shift else self.prevSentence()
        elif key == "]":
            self.nudgeSpeed(0.05)
        elif key == "[":
            self.nudgeSpeed(-0.05)
        elif key in ("PageDown", "PageUp"):
            self.turnPage(1 if key == "PageDown" else -1)
        else:
            self.pageKey.emit(key, shift, ctrl)

    pageKey = Signal(str, bool, bool)

    def _on_tick(self) -> None:
        if self.player.is_active and not self.player.is_paused:
            self.progressChanged.emit()
        if self._sleep_deadline is not None:
            if time.monotonic() >= self._sleep_deadline:
                self._sleep_deadline = None
                if self.player.is_active and not self.player.is_paused:
                    self.reader.toggle_pause()
                self.toast.emit(self.tr("Sleep timer: paused."))
            self.playbackChanged.emit()

    def _elapsed_total(self) -> tuple[float, float]:
        segs = self.reader.segments
        if not segs:
            return 0.0, 0.0
        spc = self.reader.seconds_per_char()
        lens = [s.seconds + s.seg.pause_after if s.state == READY else len(s.text) * spc + s.seg.pause_after for s in segs]
        total = sum(lens)
        idx, offset = self.player.position()
        if idx is None:
            idx = self.reader.playing_index
        if idx is None:
            return 0.0, total
        return sum(lens[:idx]) + offset, total

    def _record_rtf(self) -> None:
        rtf = self.reader.real_time_factor()
        if self.reader.ready_count >= 3:
            engine = self.worker.engine
            key = f"{self.settings.model_id}/{getattr(engine, 'backend', '')}"
            if abs(self.settings.measured_rtf.get(key, 0) - rtf) > 0.05:
                self.settings.measured_rtf[key] = round(rtf, 3)
                self._save_settings(quiet=True)

    def _reader_audio_for_export(self, book_id, chapter, model_id, voice_id):
        if (self.reader.document_id == f"{book_id}#{chapter}" and self.settings.model_id == model_id
                and self.reader.voice is not None and self.reader.voice.id == voice_id):
            return self.reader.audio_for_export()
        return None

    # ================================================================
    # Contents: chapters, bookmarks, search
    # ================================================================

    def _refresh_chapters(self) -> None:
        rec = self._record()
        if not rec:
            self.chaptersModel.set_rows([])
            return
        spc = self.reader.seconds_per_char()
        rows = []
        for i, title in enumerate(rec.chapter_titles):
            state, prog = self.exporter.chapter_status(rec.id, i)
            chars = rec.chapter_chars[i] if i < len(rec.chapter_chars) else 0
            rows.append({"index": i, "title": title, "duration": fmt_long(chars * spc), "exportState": state,
                         "exportProgress": prog, "current": i == self._chapter})
        self.chaptersModel.set_rows(rows)

    def _refresh_bookmarks(self) -> None:
        rec = self._record()
        rows = []
        if rec:
            for i, b in enumerate(rec.bookmarks):
                rows.append({"index": i, "chapter": b.chapter, "segment": b.segment, "excerpt": b.text, "note": b.note,
                             "color": b.color,
                             "chapterTitle": rec.chapter_titles[b.chapter] if b.chapter < len(rec.chapter_titles) else ""})
        self.bookmarksModel.set_rows(rows)

    def _apply_highlights_js(self) -> None:
        rec = self._record()
        if not rec:
            return
        marks = [[b.segment, b.color] for b in rec.bookmarks if b.chapter == self._chapter and b.color]
        js = ("(function(m){m.forEach(function(x){document.querySelectorAll('[data-seg=\"'+x[0]+'\"]')"
              ".forEach(function(s){s.classList.add('sp-hl-'+x[1]);});});})(" + json.dumps(marks) + ")")
        self.runJs.emit(js)

    @Slot(int, str, str)
    def addBookmark(self, segment=-1, color="", note=""):  # noqa: N802
        if self._book_id is None:
            return
        if segment < 0:
            segment = self.reader.playing_index if self.reader.playing_index is not None else max(0, self._visible[0])
        if not self.reader.segments:
            return
        segment = min(segment, len(self.reader.segments) - 1)
        self.library.add_bookmark(self._book_id, Bookmark(self._chapter, segment, self.reader.segments[segment].text,
                                                          note=note, color=color))
        self._refresh_bookmarks()
        self._apply_highlights_js()
        self.toast.emit(self.tr("Highlight added.") if color else self.tr("Bookmark added."))

    @Slot(int)
    def removeBookmark(self, index):  # noqa: N802
        if self._book_id:
            self.library.remove_bookmark(self._book_id, index)
            self._refresh_bookmarks()

    @Slot(int, int)
    def jumpTo(self, chapter, segment):  # noqa: N802
        if chapter != self._chapter:
            self._save_position()
            self._open_chapter(chapter, segment, scroll=None)
        else:
            self.runJs.emit(f"sarphat.scrollTo({segment}, true)")

    @Slot(str)
    def copyText(self, text):  # noqa: N802
        QGuiApplication.clipboard().setText(text)

    @Slot(int, result=str)
    def segmentText(self, n):  # noqa: N802
        return self.reader.segments[n].text if 0 <= n < len(self.reader.segments) else ""

    @Slot(str, bool)
    def search(self, query, ignore_marks=False):
        rec = self._record()
        if not rec or not query.strip():
            self.searchModel.set_rows([])
            return
        book = self.library.book(rec.id)
        q = search_key(query.strip(), ignore_marks)
        rows = []
        for ci, ch in enumerate(book.chapters):
            for pi, para in enumerate(ch.paragraphs):
                k = search_key(para, ignore_marks)
                pos = k.find(q)
                if pos < 0:
                    continue
                # Map back approximately for the snippet (marks may have been removed).
                ratio = len(para) / max(1, len(k))
                at = int(pos * ratio)
                snippet = _snippet(para, at, len(query))
                rows.append({"chapter": ci, "paragraph": pi, "snippet": snippet, "chapterTitle": ch.title, "segment": -1})
                if len(rows) >= 300:
                    break
            if len(rows) >= 300:
                break
        self.searchModel.set_rows(rows)

    @Slot(int, int)
    def openSearchResult(self, chapter, paragraph):  # noqa: N802
        def seg_for(par: int) -> int:
            return next((s.index for s in self.reader.segments if s.seg.paragraph >= par), 0)

        if chapter != self._chapter:
            self._save_position()
            self._open_chapter(chapter, 0, scroll=None)
            self._pending_segment = seg_for(paragraph)
        else:
            self.runJs.emit(f"sarphat.scrollTo({seg_for(paragraph)}, true)")

    # ================================================================
    # Appearance / settings
    # ================================================================

    def _save_settings(self, quiet: bool = False) -> None:
        settings_mod.save(self.settings)
        if not quiet:
            self.settingsChanged.emit()

    @Slot(str, "QVariant")
    def setSetting(self, key, value):  # noqa: N802
        if not hasattr(self.settings, key):
            return
        current = getattr(self.settings, key)
        if isinstance(current, bool):
            value = bool(value)
        elif isinstance(current, int) and not isinstance(current, bool):
            value = int(value)
        elif isinstance(current, float):
            value = float(value)
        setattr(self.settings, key, value)
        self._save_settings()
        if key in ("theme",):
            self.themeChanged.emit()
        if key == "paragraph_pause":
            self.reader.paragraph_pause = self.settings.paragraph_pause_seconds
        if key in ("theme", "font", "font_size", "line_height", "paragraph_spacing", "margins", "justify", "layout",
                   "dim_rest"):
            self._apply_theme_js()
        if key == "ui_language":
            self.languageRequested.emit(str(value))

    languageRequested = Signal(str)

    def _on_color_scheme(self, scheme) -> None:
        self._os_dark = scheme == Qt.ColorScheme.Dark
        self.themeChanged.emit()
        self._apply_theme_js()

    def _apply_theme_js(self) -> None:
        s = self.settings
        pal = theme.palette(s.theme, self._os_dark)
        font = s.font if s.font != "Publisher's font" else "Noto Sans Myanmar"
        vars_ = {
            "bg": pal["bg"], "text": pal["text"], "textMuted": pal["textMuted"], "accent": pal["accent"],
            "highlight": pal["highlight"], "highlightBar": pal["highlightBar"],
            "font": f'"{font}", "Noto Sans Myanmar", "Padauk", "Myanmar Text", sans-serif',
            "size": f"{s.font_size}px", "lineHeight": str(s.line_height), "paraSpacing": f"{s.paragraph_spacing}em",
            "margin": f"{theme.MARGINS.get(s.margins, 56)}px",
        }
        payload = {"vars": vars_, "layout": s.layout, "dim": s.dim_rest, "justify": s.justify,
                   "publisherFont": s.font == "Publisher's font", "reduceMotion": False}
        self.runJs.emit(f"window.sarphat && sarphat.applyTheme({json.dumps(json.dumps(payload))})")

    @Slot(result="QVariantList")
    def readingFonts(self):  # noqa: N802
        from PySide6.QtGui import QFontDatabase

        have = set(QFontDatabase.families())
        return [f for f in theme.READING_FONTS if f in have or f == "Publisher's font"]

    # ================================================================
    # Models & voices
    # ================================================================

    def _refresh_models(self) -> None:
        rows = []
        for spec in catalog.MODELS.values():
            backend = self.settings.backend if self.settings.backend in spec.backends else (best_backend(spec) or next(iter(spec.backends)))
            bf = spec.backends[backend]
            ok, why = catalog.backend_available(backend)
            installed = download.is_installed(spec, backend)
            dl = self._downloads.get(spec.id, {})
            measured = self.settings.measured_rtf.get(f"{spec.id}/{backend}")
            groups = list(bf.groups)
            default_groups = [self.settings.howard_quant] if bf.group_mode == "one" else groups[:1]
            rows.append({
                "id": spec.id, "name": spec.display_name, "description": spec.description, "languages": spec.languages,
                "license": spec.license, "speedClass": spec.speed_class,
                "measured": f"~{1 / measured:.1f}× real time" if measured else "",
                "backend": backend, "backends": list(spec.backends),
                "sizeText": fmt_bytes(bf.size(default_groups if groups else None)),
                "installed": installed, "available": ok, "reason": why,
                "downloading": bool(dl), "progress": dl.get("fraction", 0.0), "progressText": dl.get("text", ""),
                "groups": [{"id": g, "name": next((p.name for p in spec.presets if p.id == g), g),
                            "size": fmt_bytes(sum(f.size for f in bf.groups[g]))} for g in groups],
                "groupMode": bf.group_mode, "installedGroups": download.installed_groups(spec, backend),
                "active": spec.id == self.settings.model_id, "attribution": spec.attribution,
                "diskText": fmt_bytes(download.disk_usage(spec.id)),
            })
        self.modelsModel.set_rows(rows)
        self.modelChanged.emit()

    def _select_model(self, model_id: str, initial: bool = False) -> None:
        spec = catalog.get(model_id)
        self.settings.model_id = spec.id
        backend = self.settings.backend if self.settings.backend in spec.backends else best_backend(spec)
        self._engine_voice_cache = []
        self.voicesModel.set_rows([])
        if backend and download.is_installed(spec, backend):
            opts = {}
            if spec.id == "nara-mini-v1":
                rec = self._record()
                opts["english_words"] = rec.english_words if rec else "spell"
            if backend == "gguf":
                opts["quant"] = self.settings.howard_quant
            self.worker.set_model(spec.id, backend, **opts)
            fut = self.worker.call(lambda e: e.voices(), PRIORITY_PREVIEW)
            fut.add_done_callback(lambda f: self._downloadEvent.emit("voices", f.result() if not f.exception() else []))
        else:
            self._model_state = "idle"
        if not initial:
            self._save_settings()
        self._refresh_models()

    @Slot(str)
    def setModel(self, model_id):  # noqa: N802
        if model_id == self.settings.model_id:
            return
        old_voice = self._voice()
        # Stop generating with the old model's voice: those requests would reach
        # the new engine (e.g. a Nara voice on Howard) and fail sentence by sentence.
        self.reader.cancel_generation()
        self._select_model(model_id)
        self._pending_model_switch = old_voice is not None

    _pending_model_switch = False

    @Slot(str)
    def setVoice(self, voice_id):  # noqa: N802
        current = self.settings.voice_for(self.settings.model_id)
        if current and current != voice_id:
            self.settings.previous_voices[self.settings.model_id] = current
        self.settings.voices[self.settings.model_id] = voice_id
        self._save_settings()
        v = self._voice()
        if v is not None and self.reader.segments:
            self.reader.set_voice(self.settings.model_id, v)
        self.modelChanged.emit()

    @Slot(str)
    def setEnglishWords(self, mode):  # noqa: N802
        if self._book_id:
            self.library.update(self._book_id, english_words=mode)
        if self.settings.model_id == "nara-mini-v1" and self.worker.engine is not None:
            self.worker.call(lambda e: setattr(e, "english_words", mode))
            v = self._voice()
            if v and self.reader.segments:
                self.reader.set_voice(self.settings.model_id, v)
        self.bookChanged.emit()

    @Property(str, notify=bookChanged)
    def englishWords(self):  # noqa: N802
        rec = self._record()
        return rec.english_words if rec else "spell"

    # Every voice is previewed with the same short sentence (the first line of
    # the recording passage), so voices are easy to compare and samples cache.
    PREVIEW_TEXT = "ဒီနေ့ ရာသီဥတု သာယာပါတယ်။"
    _preview_cache: dict = {}
    _preview_seq = 0

    def _play_preview(self, audio) -> None:
        if self.reader.is_playing:
            self.playPause()  # one voice at a time
        self.preview_player.stop()
        self.preview_player.rate = self.player.rate
        self.preview_player.enqueue(audio, 0, 0)

    @Slot(str)
    def previewVoice(self, voice_id):  # noqa: N802
        if not self._ensure_model_ready():
            return
        voice = next((v for v in self._engine_voice_cache if v.id == voice_id), None)
        if voice is None:
            return
        key = (self.settings.model_id, voice_id)
        self._preview_seq += 1
        seq = self._preview_seq
        cached = self._preview_cache.get(key)
        if cached is not None:
            self._play_preview(cached)
            return
        fut = self.worker.synthesize(self.PREVIEW_TEXT, voice, PRIORITY_PREVIEW)
        self.toast.emit(_fmt(self.tr("Preparing a sample of %1…"), voice.name))

        def done(f):
            if f.cancelled():
                return
            # Worker thread: hand the result to the UI thread.
            if f.exception() is not None:
                log.warning("voice preview failed: %s", f.exception())
                self._downloadEvent.emit("preview-error", _fmt(self.tr("Couldn't preview %1: %2"), voice.name, str(f.exception())))
                return
            audio, _ = f.result()
            self._preview_cache[key] = audio
            self._downloadEvent.emit("preview", {"seq": seq, "model": key[0], "voice": key[1]})

        fut.add_done_callback(done)

    @Slot(str)
    def playSample(self, model_id):  # noqa: N802
        """Onboarding: play the small bundled sample of a model."""
        import soundfile as sf

        f = ASSETS / "samples" / f"{model_id}.mp3"
        if not f.exists():
            return
        data, sr = sf.read(str(f), dtype="float32")
        if data.ndim > 1:
            data = data.mean(axis=1)
        if sr != 24000:
            import soxr

            data = soxr.resample(data, sr, 24000)
        self.preview_player.stop()
        self.preview_player.enqueue(data, 0, 0)

    @Slot(str, str, "QVariantList")
    def downloadModel(self, model_id, backend, groups):  # noqa: N802
        spec = catalog.get(model_id)
        backend = backend or best_backend(spec) or next(iter(spec.backends))
        groups = [str(g) for g in groups] if groups else None
        if spec.backends[backend].group_mode == "one" and not groups:
            groups = [self.settings.howard_quant]
        cancel = threading.Event()
        self._downloads[model_id] = {"cancel": cancel, "fraction": 0.0, "text": "Connecting…"}
        self._refresh_models()

        def progress(p) -> None:
            eta = "" if p.eta_seconds == float("inf") else f" · {fmt_long(p.eta_seconds)} left"
            speed = f" · {fmt_bytes(p.bytes_per_second)}/s" if p.bytes_per_second else ""
            self._downloadEvent.emit("progress", {"id": model_id, "fraction": p.fraction,
                                                  "text": f"{fmt_bytes(p.done)} of {fmt_bytes(p.total)}{speed}{eta}"
                                                  + (f" · {Path(p.file).name}" if p.file else "")})

        def work() -> None:
            try:
                download.download(model_id, backend, groups, progress=progress, cancel=cancel)
                self._downloadEvent.emit("done", {"id": model_id})
            except download.DownloadCancelled:
                self._downloadEvent.emit("cancelled", {"id": model_id})
            except Exception as exc:
                self._downloadEvent.emit("failed", {"id": model_id, "error": str(exc)})

        threading.Thread(target=work, name=f"download-{model_id}", daemon=True).start()

    @Slot(str)
    def cancelDownload(self, model_id):  # noqa: N802
        d = self._downloads.get(model_id)
        if d:
            d["cancel"].set()

    @Slot(str, str, "QVariantList")
    def deleteModel(self, model_id, backend, groups):  # noqa: N802
        if model_id == self.settings.model_id:
            self.reader.stop_all()
            self.worker.unload().result(10)
        download.remove(model_id, backend or None, [str(g) for g in groups] if groups else None)
        if model_id == self.settings.model_id:
            self._select_model(model_id)
        self._refresh_models()

    @Slot(str, str)
    def addUserVoice(self, file_url, name):  # noqa: N802
        from ..audio import voice_clip

        path = QUrl(file_url).toLocalFile() if file_url.startswith("file:") else file_url

        def work():
            try:
                samples = voice_clip.record() if path == "__record__" else voice_clip.load_file(path)
                voice_clip.save_user_voice("howard-0.6b", name or "My voice", samples)
                self._downloadEvent.emit("user-voice", name)
            except Exception as exc:
                self._downloadEvent.emit("import-error", str(exc))

        threading.Thread(target=work, daemon=True).start()

    # ---- Recording a voice clip ------------------------------------------------
    # idle → recording → stopped (a take to save or redo) → saving → idle

    recordingChanged = Signal()
    _rec = None
    _rec_state = "idle"
    _rec_take = None
    _rec_error = ""
    _rec_passage = 0
    _rec_heard = False

    @Property(str, notify=recordingChanged)
    def recordingState(self):  # noqa: N802
        return self._rec_state

    @Property(float, notify=recordingChanged)
    def recordingSeconds(self):  # noqa: N802
        if self._rec is not None and self._rec_state in ("recording", "stopped"):
            return self._rec.seconds
        return 0.0

    @Property(float, notify=recordingChanged)
    def recordingLevel(self):  # noqa: N802
        return self._rec.level if self._rec is not None and self._rec_state == "recording" else 0.0

    @Property(str, notify=recordingChanged)
    def recordingError(self):  # noqa: N802
        return self._rec_error

    @Property(str, notify=recordingChanged)
    def readingPassage(self):  # noqa: N802
        from ..audio import voice_clip

        return voice_clip.READING_PASSAGES[self._rec_passage % len(voice_clip.READING_PASSAGES)]

    @Property(int, constant=True)
    def recordingMinSeconds(self):  # noqa: N802
        from ..audio import voice_clip

        return int(voice_clip.MIN_SECONDS)

    @Property(int, constant=True)
    def recordingMaxSeconds(self):  # noqa: N802
        from ..audio import voice_clip

        return int(voice_clip.MAX_SECONDS)

    _mics: list = []
    _mic_default = ""

    @Property(list, notify=recordingChanged)
    def microphones(self):  # noqa: N802
        """First entry is the system default, labelled with the device it is now."""
        label = self.tr("System default")
        if self._mic_default:
            label = _fmt(self.tr("System default (%1)"), self._mic_default)
        return [label] + list(self._mics)

    @Property(int, notify=recordingChanged)
    def microphoneIndex(self):  # noqa: N802
        name = self.settings.microphone
        return self._mics.index(name) + 1 if name in self._mics else 0

    @Slot()
    def refreshMicrophones(self):  # noqa: N802
        from ..audio import voice_clip

        if self._rec is not None and self._rec.active:
            return
        try:
            self._mics, self._mic_default = voice_clip.input_devices(refresh=True)
        except Exception:
            log.exception("couldn't list microphones")
            self._mics, self._mic_default = [], ""
        self.recordingChanged.emit()

    @Slot(int)
    def setMicrophone(self, index):  # noqa: N802
        name = self._mics[index - 1] if 0 < index <= len(self._mics) else ""
        if name != self.settings.microphone:
            self.settings.microphone = name
            self._save_settings(quiet=True)
        self.recordingChanged.emit()

    @Slot()
    def nextPassage(self):  # noqa: N802
        self._rec_passage += 1
        self.recordingChanged.emit()

    @Slot()
    def startRecording(self):  # noqa: N802
        from ..audio import voice_clip

        self._discard_recording()
        if self.reader.is_playing:
            self.playPause()  # don't record the app's own reading
        self._rec = voice_clip.Recorder(device=self.settings.microphone)
        self._rec_heard = False
        self._rec_error = ""
        try:
            self._rec.start()
        except Exception as exc:
            log.exception("recording failed to start")
            self._rec = None
            self._rec_state = "idle"
            self._rec_error = _fmt(self.tr("Couldn't start the microphone: %1"), str(exc))
            self.recordingChanged.emit()
            return
        self._rec_state = "recording"
        self._rec_timer = QTimer(self)
        self._rec_timer.setInterval(80)
        self._rec_timer.timeout.connect(self._on_recording_tick)
        self._rec_timer.start()
        self.recordingChanged.emit()

    def _on_recording_tick(self) -> None:
        r = self._rec
        if r is None or self._rec_state != "recording":
            return
        if r.level > 0.0005:
            self._rec_heard = True
        if r.seconds >= 4.0 and not self._rec_heard:
            # A denied microphone still delivers frames, all zeros. The same is
            # true while macOS's first-time permission prompt is still open.
            self._stop_capture()
            self._rec_state = "idle"
            self._rec_error = self.tr(
                "No sound is coming from the microphone. If macOS just asked for access, allow it and press "
                "Start recording again. If another microphone is the right one, pick it above. Otherwise turn it on in System Settings › Privacy & Security › Microphone "
                "(for Sarphat, or for your terminal when running from source).") if sys.platform == "darwin" else self.tr(
                "No sound is coming from the microphone. Pick a different microphone above, or check that it is "
                "connected and allowed, then try again.")
        elif r.seconds >= r.max_seconds:
            self._stop_capture()
            self._rec_state = "stopped"
        self.recordingChanged.emit()

    def _stop_capture(self) -> None:
        if getattr(self, "_rec_timer", None) is not None:
            self._rec_timer.stop()
            self._rec_timer = None
        if self._rec is not None and self._rec.active:
            try:
                self._rec_take = self._rec.finish()
            except Exception as exc:
                log.exception("recording failed")
                self._rec_take = None
                self._rec_error = str(exc)

    def _discard_recording(self) -> None:
        self.preview_player.stop()
        self._stop_capture()
        self._rec = None
        self._rec_take = None

    @Slot()
    def playRecording(self):  # noqa: N802
        """Listen back to the take before saving it."""
        if self._rec_take is None or self._rec_state != "stopped":
            return
        if self.reader.is_playing:
            self.playPause()
        self.preview_player.stop()
        self.preview_player.rate = 1.0
        self.preview_player.enqueue(self._rec_take, 0, 0)

    @Slot()
    def stopRecording(self):  # noqa: N802
        if self._rec_state == "recording":
            self._stop_capture()
            self._rec_state = "stopped" if self._rec_take is not None else "idle"
            self.recordingChanged.emit()

    @Slot()
    def cancelRecording(self):  # noqa: N802
        self._discard_recording()
        self._rec_state = "idle"
        self._rec_error = ""
        self.recordingChanged.emit()

    @Slot(str)
    def saveRecording(self, name):  # noqa: N802
        from ..audio import voice_clip

        if self._rec_state == "recording":
            self._stop_capture()
        take = self._rec_take
        if take is None:
            return
        try:
            voice_clip.save_user_voice("howard-0.6b", name or self.tr("My voice"), take, self.readingPassage)
        except ValueError as exc:  # too short
            self._rec_error = str(exc)
            self._rec_state = "stopped"
            self.recordingChanged.emit()
            return
        self._discard_recording()
        self._rec_state = "idle"
        self._rec_error = ""
        self.recordingChanged.emit()
        self._downloadEvent.emit("user-voice", name or self.tr("My voice"))

    @Slot(str)
    def removeUserVoice(self, voice_id):  # noqa: N802
        from ..audio import voice_clip

        voice_clip.remove_user_voice("howard-0.6b", voice_id)
        model = "howard-0.6b"
        self._preview_cache.pop((model, voice_id), None)
        if self.settings.voice_for(model) == voice_id:
            self.settings.voices[model] = self._fallback_voice(model, exclude=voice_id)
        if self.settings.previous_voices.get(model) == voice_id:
            self.settings.previous_voices.pop(model, None)
        self._save_settings()
        self._select_model(self.settings.model_id)

    def _fallback_voice(self, model_id: str, exclude: str = "", available: set[str] | None = None) -> str:
        """The voice to use when the chosen one is gone: the one picked before it,
        else the model's first preset."""
        spec = catalog.get(model_id)
        presets = [p.id for p in spec.presets]
        prev = self.settings.previous_voices.get(model_id, "")
        ok = (lambda v: v in available) if available is not None else (
            lambda v: v in presets or any(u.id == v for u in user_voices(model_id)))
        if prev and prev != exclude and ok(prev):
            return prev
        return next((p for p in presets if p != exclude and (available is None or p in available)),
                    presets[0] if presets else "")

    def _on_download_event(self, kind: str, data) -> None:
        if kind == "preview":
            audio = self._preview_cache.get((data["model"], data["voice"]))
            if audio is not None and data["seq"] == self._preview_seq:  # still the latest request
                self._play_preview(audio)
            return
        if kind == "preview-error":
            self._set_error(str(data))
            return
        if kind == "progress":
            d = self._downloads.get(data["id"])
            if d is not None:
                d["fraction"], d["text"] = data["fraction"], data["text"]
                rows = self.modelsModel.rows()
                for i, r in enumerate(rows):
                    if r["id"] == data["id"]:
                        self.modelsModel.update_row(i, progress=d["fraction"], progressText=d["text"], downloading=True)
            return
        if kind in ("done", "cancelled", "failed"):
            self._downloads.pop(data["id"], None)
            if kind == "failed":
                self._set_error(data["error"])
            if kind == "done":
                self.toast.emit(_fmt(self.tr("%1 is ready."), catalog.get(data['id']).display_name))
                if data["id"] == self.settings.model_id or not self.worker.engine:
                    self._select_model(data["id"])
            self._refresh_models()
            return
        if kind == "voices":
            self._engine_voice_cache = list(data)
            ids = {v.id for v in data}
            model = self.settings.model_id
            if ids and self.settings.voice_for(model) not in ids:
                self.settings.voices[model] = self._fallback_voice(model, available=ids)
                self._save_settings(quiet=True)
            user = {v.id for v in user_voices(self.settings.model_id)}
            self.voicesModel.set_rows([{"id": v.id, "name": v.name, "kind": v.kind, "user": v.id in user} for v in data])
            v = self._voice()
            if v is not None:
                self.reader.voice = v
                if self._pending_model_switch and self.reader.segments:
                    self._pending_model_switch = False
                    self.reader.set_voice(self.settings.model_id, v)
                    self._on_page_ready_after_resplit()
            self.modelChanged.emit()
            return
        if kind == "user-voice":
            self.toast.emit(_fmt(self.tr("Added voice “%1”."), data))
            self._select_model(self.settings.model_id)
            return
        if kind == "import-error":
            self._set_error(str(data))
            return
        if kind == "import-done":
            self._refresh_library()
            if data:
                self.toast.emit(self.tr("Added %n book(s).", "", int(data)))

    def _on_page_ready_after_resplit(self) -> None:
        # Segment boundaries change per model: reload the page so spans match.
        if self._book_id is not None:
            seg = self.reader.playing_index or 0
            playing = self.reader.is_playing or self.reader.is_generating
            self._open_chapter(self._chapter, seg, None, autoplay=playing)
            self.toast.emit(_fmt(self.tr("Switched to %1."), catalog.get(self.settings.model_id).display_name))

    def _on_worker_status(self, state: str, msg: str) -> None:
        if state == "loading":
            self._model_state, self._model_message = "loading", (
                f"Loading {catalog.get(msg).display_name}…" if msg in catalog.MODELS else msg)
        elif state == "ready":
            self._model_state, self._model_message = "ready", ""
        elif state == "error":
            self._model_state, self._model_message = "error", msg
            self._set_error(msg)
        self.modelChanged.emit()
        self.playbackChanged.emit()

    # ================================================================
    # Export
    # ================================================================

    @Slot(str, int, int, result="QVariantMap")
    def exportEstimate(self, scope, first, last):  # noqa: N802
        rec = self._record()
        if not rec:
            return {}
        chapters = self._scope_chapters(scope, first, last)
        engine = self.worker.engine
        rtf = self.settings.measured_rtf.get(f"{self.settings.model_id}/{getattr(engine, 'backend', '')}")
        e = estimate(self.library, rec.id, chapters, self.settings.model_id, rtf, self.settings.bitrate)
        host = "this Mac" if sys.platform == "darwin" else "this computer"
        return {
            "text": f"{e['chapters']} chapter{'s' if e['chapters'] != 1 else ''} · ~{fmt_long(e['audio_seconds'])} audio · "
                    f"~{fmt_long(e['generate_seconds'])} to generate on {host} · ~{fmt_bytes(e['bytes'])}",
        }

    def _scope_chapters(self, scope: str, first: int, last: int) -> list[int]:
        rec = self._record()
        n = len(rec.chapter_titles) if rec else 0
        if scope == "chapter":
            return [self._chapter]
        if scope == "range":
            a, b = sorted((max(0, first), min(n - 1, last)))
            return list(range(a, b + 1))
        return list(range(n))

    @Slot(str, int, int, str, int, str)
    def startExport(self, scope, first, last, output, bitrate, folder_url):  # noqa: N802
        rec = self._record()
        voice = self._voice()
        if not rec or voice is None or not self._ensure_model_ready():
            if voice is None:
                self._set_error(self.tr("Choose a voice before exporting."))
            return
        folder = QUrl(folder_url).toLocalFile() if folder_url.startswith("file:") else folder_url
        folder = folder or self.settings.export_folder or str(paths.default_export_dir())
        self.settings.export_folder, self.settings.export_output, self.settings.bitrate = folder, output, bitrate
        self._save_settings()
        self._export_job = self.exporter.enqueue(
            rec.id, self._scope_chapters(scope, first, last), Path(folder), self.settings.model_id, voice, output, bitrate,
            self.settings.paragraph_pause_seconds)
        self.exportChanged.emit()

    @Slot()
    def pauseExport(self):  # noqa: N802
        self.exporter.resume() if self.exporter.paused else self.exporter.pause()
        self.exportChanged.emit()

    @Slot()
    def cancelExport(self):  # noqa: N802
        self.exporter.cancel()
        self.exportChanged.emit()

    @Slot()
    def dismissExport(self):  # noqa: N802
        """Hide the finished/failed/cancelled export status from the top bar."""
        if not self.exporter.active_jobs():
            self._export_job = None
            self.exportChanged.emit()

    def _on_export_event(self, job_id: str) -> None:
        job = next((j for j in self.exporter.jobs if j.id == job_id), None)
        if job is not None:
            self._export_job = job
            if job.status == "done":
                self.exportFinished.emit(_fmt(self.tr("“%1” exported (%2 file(s))."), job.book_title, len(job.outputs)))
            elif job.status == "failed":
                self._set_error(_fmt(self.tr("Export failed: %1"), job.error))
        if job is not None and job.book_id == self._book_id:
            self._refresh_chapters()
        self.exportChanged.emit()

    exportFinished = Signal(str)

    # ================================================================
    # Misc
    # ================================================================

    def _set_page(self, page: str) -> None:
        if page != self._page:
            self._page = page
            self.pageChanged.emit()

    def _set_error(self, msg: str) -> None:
        self._error = msg
        self.errorChanged.emit()

    @Slot()
    def clearError(self):  # noqa: N802
        self._set_error("")

    @Slot()
    def finishOnboarding(self):  # noqa: N802
        self.settings.onboarded = True
        self._save_settings()

    @Slot(str)
    def setOnboardingModel(self, model_id):  # noqa: N802
        self._select_model(model_id)

    media_info_changed = Signal()

    def _update_media_info(self) -> None:
        self.media_info_changed.emit()

    def media_info(self) -> dict:
        return {"title": self.chapterTitle, "album": self.bookTitle, "artist": self.bookAuthor,
                "playing": self.playState == "playing", "elapsed": self.elapsed, "duration": self.duration,
                "cover": QUrl(self.coverUrl).toLocalFile() if self.coverUrl else ""}

    def shutdown(self) -> None:
        self._save_position()
        self.reader.stop_all()
        self.exporter.cancel()
        self.player.close()
        self.preview_player.close()
        self.worker.shutdown()
