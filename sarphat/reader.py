"""Reader state machine (port of ReaderModel): generate ahead of playback,
buffer by measured real-time factor, follow/skip, WAV export.

Qt-agnostic: observers register `on_change(what)` and are called from worker
threads; the UI marshals to its main thread.
"""

from __future__ import annotations

import logging
import threading
import time
from dataclasses import dataclass, field
from pathlib import Path
from typing import Callable

import numpy as np

from .audio.export import write_wav
from .audio.player import SegmentPlayer
from .text.splitter import PARAGRAPH_PAUSE, Segment, make_segments
from .tts import catalog
from .tts.base import Cancelled, Voice
from .tts.worker import PRIORITY_READER, TTSWorker

log = logging.getLogger(__name__)

IDLE, PENDING, GENERATING, READY, FAILED = "idle", "pending", "generating", "ready", "failed"


@dataclass
class SegState:
    seg: Segment
    state: str = IDLE
    samples: np.ndarray = field(default_factory=lambda: np.zeros(0, dtype=np.float32))
    seconds: float = 0.0
    generation_time: float = 0.0

    @property
    def index(self) -> int:
        return self.seg.index

    @property
    def text(self) -> str:
        return self.seg.text


class ReaderModel:
    MINIMUM_LEAD = 3.0
    MAXIMUM_LEAD = 45.0

    def __init__(self, worker: TTSWorker, player: SegmentPlayer | None = None):
        self.worker = worker
        self.player = player or SegmentPlayer(worker.sample_rate)
        self.player.on_segment_change = self._on_segment_change
        self.segments: list[SegState] = []
        self.document_id: str | None = None
        self.model_id: str = "nara-mini-v1"
        self.voice: Voice | None = None
        self.paragraph_pause = PARAGRAPH_PAUSE
        self.playing_index: int | None = None
        self.is_generating = False
        self.is_buffering = False
        self.buffered_seconds = 0.0
        self.error: str = ""
        self.on_change: Callable[[str], None] = lambda what: None
        self.on_reached_end: Callable[[], None] = lambda: None
        self._lock = threading.RLock()
        self._gen_cancel: threading.Event | None = None
        self._gen_thread: threading.Thread | None = None
        self._follow_from: int | None = None
        self._next_to_queue = 0

    # ---- document -------------------------------------------------------

    def open(self, text: str, document_id: str, model_id: str | None = None) -> None:
        """Open text as a page without generating anything yet."""
        self.stop_all()
        if model_id:
            self.model_id = model_id
        spec = catalog.get(self.model_id)
        with self._lock:
            self.error = ""
            self.document_id = document_id
            self.segments = [SegState(s) for s in make_segments(
                text, spec.max_segment_chars, spec.target_segment_chars, spec.merge_below)]
        self.on_change("segments")

    def close(self) -> None:
        self.stop_all()
        with self._lock:
            self.document_id = None
            self.segments = []
        self.on_change("segments")

    def set_voice(self, model_id: str, voice: Voice) -> None:
        """Changing model/voice mid-chapter regenerates from the current segment."""
        changed_model = model_id != self.model_id
        playing = self.playing_index
        self.model_id, self.voice = model_id, voice
        if self.segments and self.document_id is not None:
            if changed_model:  # segment limits differ per model: re-split
                text = "\n".join(self._paragraph_texts())
                doc = self.document_id
                self.open(text, doc, model_id)
            else:
                self.stop_all()
                with self._lock:
                    for s in self.segments:
                        s.state, s.samples, s.seconds = IDLE, np.zeros(0, np.float32), 0.0
            if playing is not None:
                self.start_reading(min(playing, len(self.segments) - 1))
        self.on_change("voice")

    def _paragraph_texts(self) -> list[str]:
        paras: dict[int, list[str]] = {}
        for s in self.segments:
            paras.setdefault(s.seg.paragraph, []).append(s.text)
        return [" ".join(v) for _, v in sorted(paras.items())]

    # ---- derived ----------------------------------------------------------

    @property
    def is_paused(self) -> bool:
        return self.player.is_paused

    @property
    def is_playing(self) -> bool:
        return self.player.is_active and not self.player.is_paused

    @property
    def rate(self) -> float:
        return self.player.rate

    @rate.setter
    def rate(self, value: float) -> None:
        self.player.rate = value
        self.on_change("rate")

    @property
    def ready_count(self) -> int:
        return sum(1 for s in self.segments if s.state == READY)

    def real_time_factor(self) -> float:
        """Generation time per second of audio (warm-up excluded when possible)."""
        done = [s for s in self.segments if s.state == READY and s.seconds > 0]
        sample = done[1:] if len(done) > 1 else done
        audio = sum(s.seconds for s in sample)
        return sum(s.generation_time for s in sample) / audio if audio > 0 else 2.0

    def seconds_per_char(self) -> float:
        done = [s for s in self.segments if s.state == READY and s.seconds > 0]
        chars = sum(len(s.text) for s in done)
        return sum(s.seconds for s in done) / chars if chars else 0.075

    def remaining_audio_estimate(self) -> float:
        pending = [s for s in self.segments if s.state in (PENDING, GENERATING)]
        return sum(len(s.text) for s in pending) * self.seconds_per_char()

    def time_left(self, from_index: int | None = None) -> float:
        """Estimated seconds of audio from a segment to the end of the document."""
        start = self.playing_index if from_index is None else from_index
        start = start or 0
        spc = self.seconds_per_char()
        total = 0.0
        for s in self.segments[start:]:
            total += s.seconds if s.state == READY else len(s.text) * spc
        return total / max(0.1, self.rate)

    def audio_for_export(self) -> list[tuple[np.ndarray, float]] | None:
        """All segment audio when the whole document is ready (exporter reuse)."""
        with self._lock:
            if not self.segments or any(s.state != READY for s in self.segments):
                return None
            return [(s.samples, s.seg.pause_after) for s in self.segments]

    # ---- reading ----------------------------------------------------------

    def start_reading(self, index: int) -> None:
        """Play from a sentence, generating it and everything after it that isn't ready."""
        if not (0 <= index < len(self.segments)) or self.voice is None:
            return
        needs = any(s.state != READY for s in self.segments[index:])
        if self.segments[index].state != READY or (needs and not self.is_generating):
            self._start_generation(index)
        self.play(index)

    def resume_index(self) -> int:
        return self.playing_index if self.playing_index is not None else 0

    def play(self, index: int) -> None:
        self._follow_from = None  # stopping the old queue isn't reaching the end
        self.player.stop()
        self._follow_from = index
        self._next_to_queue = index
        self._queue_ready()
        self.on_change("playback")

    def toggle_pause(self) -> None:
        if self.player.is_paused:
            self.player.resume()
        elif self.player.is_active:
            self.player.pause()
        elif self.segments:
            self.start_reading(self.resume_index())
        self.on_change("playback")

    def next(self) -> None:
        self._step(+1)

    def previous(self) -> None:
        self._step(-1)

    def _step(self, delta: int) -> None:
        cur = self.playing_index
        if cur is None:
            return
        target = cur + delta
        if 0 <= target < len(self.segments):
            self.start_reading(target)

    def next_paragraph(self, delta: int = 1) -> None:
        cur = self.playing_index
        if cur is None:
            return
        para = self.segments[cur].seg.paragraph + delta
        target = next((s.index for s in self.segments if s.seg.paragraph == para), None)
        if target is not None:
            self.start_reading(target)

    def skip_seconds(self, seconds: float) -> None:
        """±15 s: move inside queued audio, else jump by whole segments."""
        idx, offset = self.player.position()
        if idx is None:
            return
        if seconds > 0 and self.player.queued_seconds() * self.rate > seconds:
            self.player.skip_seconds(seconds)
            return
        if seconds < 0 and offset >= -seconds:
            self.player.skip_seconds(seconds)
            return
        # Walk segments backwards/forwards by their estimated length.
        remaining, k = abs(seconds) - (offset if seconds < 0 else 0), idx
        spc = self.seconds_per_char()
        step = -1 if seconds < 0 else 1
        while 0 <= k + step < len(self.segments) and remaining > 0:
            k += step
            s = self.segments[k]
            remaining -= s.seconds if s.state == READY else len(s.text) * spc
        self.start_reading(k)

    def stop_playback(self) -> None:
        self._follow_from = None
        self.player.stop()
        self.is_buffering = False
        self.on_change("playback")

    def stop_all(self) -> None:
        self.cancel_generation()
        self.stop_playback()

    def export_wav(self, path: Path) -> None:
        sr = self.worker.sample_rate
        pause = np.zeros(sr // 6, dtype=np.float32)
        parts: list[np.ndarray] = []
        for s in self.segments:
            if s.state == READY:
                if parts:
                    parts.append(pause)
                parts.append(s.samples)
        write_wav(Path(path), np.concatenate(parts) if parts else np.zeros(0, np.float32), sr)

    # ---- generation -------------------------------------------------------

    def cancel_generation(self) -> None:
        if self._gen_cancel is not None:
            self._gen_cancel.set()
        self._gen_cancel = None
        self.is_generating = False
        with self._lock:
            for s in self.segments:
                if s.state in (GENERATING, PENDING):
                    s.state = IDLE

    def _start_generation(self, start: int) -> None:
        self.cancel_generation()
        self.error = ""
        with self._lock:
            for s in self.segments[start:]:
                if s.state != READY:
                    s.state = PENDING
            if not any(s.state == PENDING for s in self.segments[start:]):
                return
        cancel = threading.Event()
        self._gen_cancel = cancel
        self.is_generating = True
        voice = self.voice
        segments = self.segments

        def run() -> None:
            for k in range(start, len(segments)):
                if cancel.is_set():
                    return
                seg = segments[k]
                if seg.state != PENDING:
                    continue
                seg.state = GENERATING
                self.on_change("segment")
                try:
                    audio, gen = self.worker.synthesize(seg.text, voice, PRIORITY_READER, cancel).result()
                    if cancel.is_set():
                        return
                    seg.samples, seg.generation_time = audio, gen
                    seg.seconds = audio.size / self.worker.sample_rate
                    seg.state = READY
                except Cancelled:
                    return
                except Exception as exc:  # noqa: BLE001
                    if cancel.is_set():
                        return
                    seg.state = FAILED
                    self.error = str(exc)
                    log.warning("segment %d failed: %s", k, exc)
                self._queue_ready()
                self.on_change("segment")
            if cancel.is_set():
                return
            self.is_generating = False
            self._queue_ready()
            self._finish_if_done()
            self.on_change("segment")

        self._gen_thread = threading.Thread(target=run, name="reader-gen", daemon=True)
        self._gen_thread.start()

    # ---- queueing ---------------------------------------------------------

    def _queue_ready(self) -> None:
        with self._lock:
            if self._follow_from is None:
                return
            ready_ahead = 0.0
            k = self._next_to_queue
            while k < len(self.segments) and self.segments[k].state in (READY, FAILED):
                if self.segments[k].state == READY:
                    ready_ahead += self.segments[k].seconds
                k += 1
            self.buffered_seconds = ready_ahead
            if not self.player.is_active:
                still = self.is_generating and k < len(self.segments)
                if still:
                    rtf = self.real_time_factor() * self.rate
                    # While we play B s, generation adds B / rtf; need B ≥ (rtf − 1) × remaining.
                    needed = min(self.MAXIMUM_LEAD, max(self.MINIMUM_LEAD, (rtf - 1) * self.remaining_audio_estimate()))
                    if ready_ahead < needed:
                        if not self.is_buffering:
                            self.is_buffering = True
                            self.on_change("buffering")
                        return
            if self.is_buffering:
                self.is_buffering = False
                self.on_change("buffering")
            while self._next_to_queue < len(self.segments):
                s = self.segments[self._next_to_queue]
                if s.state == FAILED:
                    self._next_to_queue += 1
                    continue
                if s.state != READY:
                    break
                pause = self.paragraph_pause if s.seg.pause_after >= PARAGRAPH_PAUSE else s.seg.pause_after
                self.player.enqueue(s.samples, s.index, pause)
                self._next_to_queue += 1

    def _on_segment_change(self, index: int | None) -> None:
        self.playing_index = index
        if index is None:
            self._queue_ready()  # ran dry: rebuffer
            self._finish_if_done()
        self.on_change("playing")

    def _finish_if_done(self) -> None:
        if (self._follow_from is not None and not self.is_generating and not self.player.is_active
                and self.segments and self._next_to_queue >= len(self.segments)):
            self._follow_from = None
            self.on_reached_end()
