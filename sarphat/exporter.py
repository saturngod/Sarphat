"""Chapter / whole-book MP3 export as a background job queue with resume.

- Output: one MP3 per chapter in `<folder>/<Book title>/NN - <Chapter>.mp3`,
  and/or one combined MP3 with ID3 CHAP/CTOC chapter marks.
- Resume: finished chapter files are skipped; synthesized segments are cached
  as float32 `.npy` in `cache/export/<book>/<model-voice>/<chapter>/` until
  every file that needs them is written.
- Shares the single TTS worker at export priority; while the reader is playing
  the export pauses or slows down (setting).
"""

from __future__ import annotations

import logging
import shutil
import threading
import time
import uuid
from dataclasses import dataclass, field
from pathlib import Path
from typing import Callable

import numpy as np

from . import paths
from .audio.export import ChapterMark, MP3Writer, Tags, chapter_file_name, join, safe_file_name
from .library import Library
from .text.splitter import PARAGRAPH_PAUSE, make_segments
from .tts import catalog
from .tts.base import Cancelled, Voice
from .tts.worker import PRIORITY_EXPORT, TTSWorker

log = logging.getLogger(__name__)


@dataclass
class ChapterState:
    state: str = "queued"  # queued | exporting | done | failed | skipped
    progress: float = 0.0
    error: str = ""


@dataclass
class ExportJob:
    book_id: str
    book_title: str
    chapters: list[int]
    folder: Path
    output: str  # per_chapter | single | both
    bitrate: int
    model_id: str
    voice: Voice
    paragraph_pause: float = PARAGRAPH_PAUSE
    id: str = field(default_factory=lambda: uuid.uuid4().hex[:8])
    status: str = "queued"  # queued | running | paused | done | failed | cancelled
    error: str = ""
    chapter_states: dict[int, ChapterState] = field(default_factory=dict)
    audio_seconds: float = 0.0
    gen_seconds: float = 0.0
    chars_done: int = 0
    chars_total: int = 0
    outputs: list[Path] = field(default_factory=list)
    cancel: threading.Event = field(default_factory=threading.Event)
    waiting_for_reader: bool = False  # held back while the reader plays ("pause" mode)

    @property
    def book_folder(self) -> Path:
        return self.folder / safe_file_name(self.book_title)

    @property
    def progress(self) -> float:
        return self.chars_done / self.chars_total if self.chars_total else 0.0

    @property
    def done_count(self) -> int:
        return sum(1 for s in self.chapter_states.values() if s.state in ("done", "skipped"))

    @property
    def eta_seconds(self) -> float | None:
        if self.chars_done == 0 or self.gen_seconds == 0:
            return None
        return self.gen_seconds / self.chars_done * (self.chars_total - self.chars_done)


def estimate(library: Library, book_id: str, chapters: list[int], model_id: str, rtf: float | None = None,
             bitrate: int = 64) -> dict:
    """Rough numbers for the Export sheet: audio length, generation time, file size."""
    rec = library.record(book_id)
    chars = sum(rec.chapter_chars[c] for c in chapters if c < len(rec.chapter_chars)) if rec else 0
    seconds_per_char = 0.075  # measured average for Burmese speech
    audio = chars * seconds_per_char
    if rtf is None:
        rtf = 0.25 if model_id == "nara-mini-v1" else (0.8 if catalog.is_apple_silicon() else 2.5)
    return {
        "chapters": len(chapters),
        "audio_seconds": audio,
        "generate_seconds": audio * rtf,
        "bytes": int(audio * bitrate * 1000 / 8),
    }


class Exporter:
    def __init__(self, library: Library, worker: TTSWorker,
                 reader_playing: Callable[[], bool] = lambda: False,
                 while_playing: Callable[[], str] = lambda: "pause",
                 reader_audio: Callable[[str, int, str, str], list[tuple[np.ndarray, float]] | None] | None = None):
        self.library = library
        self.worker = worker
        self.reader_playing = reader_playing
        self.while_playing = while_playing
        self.reader_audio = reader_audio
        self.jobs: list[ExportJob] = []
        self.on_change: Callable[[ExportJob], None] = lambda job: None
        self._cv = threading.Condition()
        self._paused = False
        self._thread: threading.Thread | None = None

    # ---- public API -------------------------------------------------------

    def enqueue(self, book_id: str, chapters: list[int], folder: Path, model_id: str, voice: Voice,
                output: str = "per_chapter", bitrate: int = 64, paragraph_pause: float = PARAGRAPH_PAUSE) -> ExportJob:
        rec = self.library.record(book_id)
        if rec is None:
            raise ValueError("The book was removed from the library.")
        chapters = sorted({c for c in chapters if 0 <= c < len(rec.chapter_titles)})
        job = ExportJob(book_id, rec.title, chapters, Path(folder), output, bitrate, model_id, voice, paragraph_pause)
        job.chapter_states = {c: ChapterState() for c in chapters}
        job.chars_total = sum(rec.chapter_chars[c] for c in chapters if c < len(rec.chapter_chars))
        with self._cv:
            self.jobs.append(job)
            self._cv.notify_all()
            if self._thread is None or not self._thread.is_alive():
                self._thread = threading.Thread(target=self._run, name="exporter", daemon=True)
                self._thread.start()
        self.on_change(job)
        return job

    def pause(self) -> None:
        with self._cv:
            self._paused = True
        for j in self.active_jobs():
            j.status = "paused"
            self.on_change(j)

    def resume(self) -> None:
        with self._cv:
            self._paused = False
            self._cv.notify_all()
        for j in self.active_jobs():
            j.status = "running" if j.status == "paused" else j.status
            self.on_change(j)

    @property
    def paused(self) -> bool:
        return self._paused

    def cancel(self, job_id: str | None = None) -> None:
        for j in list(self.jobs):
            if job_id is None or j.id == job_id:
                if j.status in ("queued", "running", "paused"):
                    j.cancel.set()
                    j.status = "cancelled"
                    self.on_change(j)
        with self._cv:
            self._cv.notify_all()

    def active_jobs(self) -> list[ExportJob]:
        return [j for j in self.jobs if j.status in ("queued", "running", "paused")]

    def chapter_status(self, book_id: str, chapter: int) -> tuple[str, float]:
        """("none"|"queued"|"exporting"|"done"|"failed", progress) for the contents drawer."""
        for j in reversed(self.jobs):
            if j.book_id == book_id and chapter in j.chapter_states and j.status != "cancelled":
                s = j.chapter_states[chapter]
                return ("done" if s.state == "skipped" else s.state), s.progress
        rec = self.library.record(book_id)
        if rec and str(chapter) in rec.exported:
            return "done", 1.0
        return "none", 0.0

    def wait(self, timeout: float | None = None) -> bool:
        """Block until no job is active (CLI)."""
        end = None if timeout is None else time.monotonic() + timeout
        while self.active_jobs():
            if end is not None and time.monotonic() > end:
                return False
            time.sleep(0.1)
        return True

    # ---- worker thread ------------------------------------------------------

    def _run(self) -> None:
        while True:
            with self._cv:
                job = next((j for j in self.jobs if j.status in ("queued", "paused")), None)
                if job is None:
                    self._thread = None
                    return
            try:
                job.status = "running"
                self.on_change(job)
                self._run_job(job)
                if not job.cancel.is_set():
                    job.status = "done"
            except Cancelled:
                job.status = "cancelled"
            except Exception as exc:
                log.exception("export failed")
                job.status, job.error = "failed", str(exc)
            self.on_change(job)

    def _gate(self, job: ExportJob) -> None:
        """Honour pause and the reader having priority."""
        while True:
            if job.cancel.is_set():
                raise Cancelled()
            with self._cv:
                if self._paused:
                    self._cv.wait(0.25)
                    continue
            if self.reader_playing():
                if self.while_playing() == "pause":
                    if not job.waiting_for_reader:
                        job.waiting_for_reader = True
                        self.on_change(job)
                    time.sleep(0.25)
                    continue
                time.sleep(0.5)  # "slow": leave room for the reader between segments
            if job.waiting_for_reader:
                job.waiting_for_reader = False
                self.on_change(job)
            return

    def _cache_dir(self, job: ExportJob, chapter: int) -> Path:
        key = f"{job.model_id}-{job.voice.id.replace(':', '_')}"
        return paths.cache_dir() / "export" / job.book_id / key / str(chapter)

    def _chapter_audio(self, job: ExportJob, chapter: int, text: str, title_progress: Callable[[float], None]):
        """Synthesized (samples, pause) pieces for one chapter, using and filling the cache."""
        if self.reader_audio is not None:
            reused = self.reader_audio(job.book_id, chapter, job.model_id, job.voice.id)
            if reused:
                title_progress(1.0)
                return reused
        spec = catalog.get(job.model_id)
        segments = make_segments(text, spec.max_segment_chars, spec.target_segment_chars, spec.merge_below)
        cache = self._cache_dir(job, chapter)
        cache.mkdir(parents=True, exist_ok=True)
        pieces: list[tuple[np.ndarray, float]] = []
        for k, seg in enumerate(segments):
            pause = job.paragraph_pause if seg.pause_after >= PARAGRAPH_PAUSE else seg.pause_after
            f = cache / f"{k:05d}.npy"
            if f.exists():
                audio = np.load(f)
            else:
                self._gate(job)
                fut = self.worker.synthesize(seg.text, job.voice, PRIORITY_EXPORT, job.cancel)
                audio, gen = fut.result()
                job.gen_seconds += gen
                tmp = f.with_name(f.stem + ".tmp.npy")
                np.save(tmp, audio)
                tmp.replace(f)
            job.audio_seconds += audio.size / self.worker.sample_rate
            job.chars_done += len(seg.text)
            pieces.append((audio, pause))
            title_progress((k + 1) / len(segments))
        return pieces

    def _run_job(self, job: ExportJob) -> None:
        rec = self.library.record(job.book_id)
        if rec is None:
            raise RuntimeError("The book was removed from the library.")
        book = self.library.book(job.book_id)
        sr = self.worker.sample_rate
        cover = book.cover_bytes()
        comment = f"Read by {catalog.get(job.model_id).display_name} · voice {job.voice.name} · Sarphat"
        total = len(book.chapters)
        per_chapter = job.output in ("per_chapter", "both")
        single = job.output in ("single", "both")
        job.book_folder.mkdir(parents=True, exist_ok=True)

        combined: MP3Writer | None = None
        marks: list[ChapterMark] = []
        combined_path = job.book_folder / f"{safe_file_name(rec.title)}.mp3"
        if single:
            combined = MP3Writer(combined_path, sr, job.bitrate)
        try:
            for chapter in job.chapters:
                state = job.chapter_states[chapter]
                ch = book.chapters[chapter]
                dest = job.book_folder / chapter_file_name(chapter, total, ch.title)
                if per_chapter and dest.exists() and not single:
                    state.state, state.progress = "skipped", 1.0
                    job.chars_done += len(ch.text)
                    self.on_change(job)
                    continue
                state.state = "exporting"
                self.on_change(job)

                def progress(f: float, state=state) -> None:
                    state.progress = f * 0.97
                    self.on_change(job)

                try:
                    pieces = self._chapter_audio(job, chapter, ch.text, progress)
                except Cancelled:
                    raise
                except Exception as exc:
                    state.state, state.error = "failed", str(exc)
                    self.on_change(job)
                    raise
                samples = join(pieces, sr)
                tags = Tags(title=ch.title, album=rec.title, artist=rec.author, track=chapter + 1,
                            track_count=total, comment=comment, cover=cover)
                if per_chapter and not dest.exists():
                    w = MP3Writer(dest, sr, job.bitrate)
                    try:
                        w.write(samples)
                        w.finish(tags)
                    except BaseException:
                        w.abort()
                        raise
                    job.outputs.append(dest)
                    self.library.set_exported(job.book_id, chapter, str(dest))
                if combined is not None:
                    start = combined.duration_ms
                    if marks:
                        gap = np.zeros(int(sr * 1.0), dtype=np.float32)  # 1 s between chapters
                        combined.write(gap)
                        start = combined.duration_ms
                    combined.write(samples)
                    marks.append(ChapterMark(ch.title, start, combined.duration_ms))
                else:
                    shutil.rmtree(self._cache_dir(job, chapter), ignore_errors=True)
                state.state, state.progress = "done", 1.0
                self.on_change(job)
            if combined is not None:
                tags = Tags(title=rec.title, album=rec.title, artist=rec.author, comment=comment, cover=cover)
                combined.finish(tags, marks)
                job.outputs.append(combined_path)
                combined = None
                for chapter in job.chapters:
                    shutil.rmtree(self._cache_dir(job, chapter), ignore_errors=True)
        finally:
            if combined is not None:
                combined.abort()
