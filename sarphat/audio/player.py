"""Gapless queue of per-segment buffers (port of SegmentPlayer).

A `sounddevice` output stream pulls from the queue in its callback. Speed
without pitch change is applied per segment with WSOLA (`audiotsm`) before the
segment is queued; changing the rate re-times queued segments that have not
started. `on_segment_change(index | None)` fires (from a notifier thread) when
a segment starts or the queue runs dry.
"""

from __future__ import annotations

import collections
import queue
import threading
from dataclasses import dataclass
from typing import Callable

import numpy as np


def time_stretch(samples: np.ndarray, rate: float) -> np.ndarray:
    """Change speed without changing pitch (WSOLA)."""
    if abs(rate - 1.0) < 1e-3 or samples.size == 0:
        return samples.astype(np.float32, copy=False)
    from audiotsm import wsola
    from audiotsm.io.array import ArrayReader, ArrayWriter

    # WSOLA loses about a frame at the end: pad, then trim to the exact length.
    padded = np.concatenate([samples.astype(np.float32), np.zeros(4096, np.float32)])
    reader = ArrayReader(padded.reshape(1, -1))
    writer = ArrayWriter(channels=1)
    wsola(channels=1, speed=rate).run(reader, writer)
    out = writer.data.reshape(-1).astype(np.float32)
    n = int(round(samples.size / rate))
    if out.size < n:
        out = np.concatenate([out, np.zeros(n - out.size, np.float32)])
    return out[:n]


@dataclass
class _Item:
    index: int
    original: np.ndarray
    pause: int  # frames of silence after
    rate: float
    data: np.ndarray  # stretched audio + silence
    pos: int = 0


class SegmentPlayer:
    def __init__(self, sample_rate: int = 24000, output: str = "sounddevice", blocksize: int = 1024):
        self.sample_rate = sample_rate
        self.on_segment_change: Callable[[int | None], None] = lambda _i: None
        self._queue: collections.deque[_Item] = collections.deque()
        self._lock = threading.RLock()
        self._paused = False
        self._rate = 1.0
        self._volume = 1.0
        self._session = 0
        self._current: int | None = None
        self._events: queue.Queue = queue.Queue()
        self._output_kind = output
        self._blocksize = blocksize
        self._stream = None
        self.played_frames = 0  # frames of the current item played (at stretched rate)
        self._notifier = threading.Thread(target=self._notify_loop, name="player-events", daemon=True)
        self._notifier.start()

    # ---- state ---------------------------------------------------------

    @property
    def is_paused(self) -> bool:
        return self._paused

    @property
    def is_active(self) -> bool:
        with self._lock:
            return bool(self._queue)

    @property
    def queued_indices(self) -> list[int]:
        with self._lock:
            return [i.index for i in self._queue]

    @property
    def rate(self) -> float:
        return self._rate

    @rate.setter
    def rate(self, value: float) -> None:
        value = float(min(3.0, max(0.5, value)))
        with self._lock:
            self._rate = value
            pending = [it for k, it in enumerate(self._queue) if k > 0 or it.pos == 0]
        for it in pending:  # re-time segments that haven't started
            data = self._render(it.original, it.pause, value)
            with self._lock:
                if it in self._queue and it.pos == 0:
                    it.data, it.rate = data, value

    @property
    def volume(self) -> float:
        return self._volume

    @volume.setter
    def volume(self, v: float) -> None:
        self._volume = float(min(1.0, max(0.0, v)))

    def position(self) -> tuple[int | None, float]:
        """(current segment, seconds into it in source time)."""
        with self._lock:
            if not self._queue:
                return None, 0.0
            it = self._queue[0]
            return it.index, min(it.pos, it.original.size / it.rate) * it.rate / self.sample_rate

    def queued_seconds(self) -> float:
        with self._lock:
            return sum((it.data.size - it.pos) for it in self._queue) / self.sample_rate

    # ---- control -------------------------------------------------------

    def _render(self, samples: np.ndarray, pause: int, rate: float) -> np.ndarray:
        audio = time_stretch(samples, rate)
        pad = int(pause / rate)
        return np.concatenate([audio, np.zeros(pad, dtype=np.float32)]) if pad else audio

    def enqueue(self, samples: np.ndarray, index: int, pause_after: float = 1.0 / 6.0) -> None:
        samples = np.asarray(samples, dtype=np.float32).reshape(-1)
        pause = int(self.sample_rate * pause_after)
        rate = self._rate
        item = _Item(index, samples, pause, rate, self._render(samples, pause, rate))
        with self._lock:
            was_idle = not self._queue
            self._queue.append(item)
            if was_idle:
                self._set_current(index)
        self._ensure_stream()

    def pause(self) -> None:
        self._paused = True

    def resume(self) -> None:
        self._paused = False
        self._ensure_stream()

    def stop(self) -> None:
        with self._lock:
            self._session += 1
            self._queue.clear()
            self._paused = False
            self._set_current(None, force=True)

    def skip_seconds(self, seconds: float) -> None:
        """Move within the current segment (clamped); used by ±15 s when the
        target stays inside the queued audio."""
        with self._lock:
            frames = int(seconds * self.sample_rate / self._rate)
            while self._queue and frames != 0:
                it = self._queue[0]
                if frames > 0:
                    left = it.data.size - it.pos
                    if frames < left:
                        it.pos += frames
                        frames = 0
                    else:
                        frames -= left
                        self._queue.popleft()
                        self._set_current(self._queue[0].index if self._queue else None)
                else:
                    it.pos = max(0, it.pos + frames)
                    frames = 0

    def close(self) -> None:
        self.stop()
        stream, self._stream = self._stream, None
        if stream is not None:
            try:
                stream.stop()
                stream.close()
            except Exception:
                pass
        self._events.put(StopIteration)

    # ---- audio thread --------------------------------------------------

    def _set_current(self, index: int | None, force: bool = False) -> None:
        if index != self._current or force:
            self._current = index
            self._events.put(index)

    def pull(self, frames: int) -> np.ndarray:
        """Fill one output block (called from the audio callback, or by tests)."""
        out = np.zeros(frames, dtype=np.float32)
        if self._paused:
            return out
        filled = 0
        with self._lock:
            while filled < frames and self._queue:
                it = self._queue[0]
                take = min(frames - filled, it.data.size - it.pos)
                out[filled:filled + take] = it.data[it.pos:it.pos + take]
                it.pos += take
                filled += take
                if it.pos >= it.data.size:
                    self._queue.popleft()
                    self._set_current(self._queue[0].index if self._queue else None)
        if self._volume != 1.0:
            out *= self._volume
        return out

    def _callback(self, outdata, frames, _time, _status) -> None:
        outdata[:, 0] = self.pull(frames)

    def _ensure_stream(self) -> None:
        if self._stream is not None or self._output_kind != "sounddevice":
            return
        import sounddevice as sd

        self._stream = sd.OutputStream(
            samplerate=self.sample_rate, channels=1, dtype="float32",
            blocksize=self._blocksize, callback=self._callback, latency="low",
        )
        self._stream.start()

    def _notify_loop(self) -> None:
        while True:
            ev = self._events.get()
            if ev is StopIteration:
                return
            try:
                self.on_segment_change(ev)
            except Exception:  # pragma: no cover - UI callback errors must not kill the thread
                import logging

                logging.getLogger(__name__).exception("on_segment_change failed")
