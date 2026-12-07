"""The single inference worker: one thread owns the loaded model and runs one
generation at a time from a priority queue. Reader requests beat export
requests. Only one model is loaded at once; switching unloads the old one.
"""

from __future__ import annotations

import heapq
import itertools
import logging
import threading
import time
from concurrent.futures import Future
from dataclasses import dataclass, field
from typing import Callable

import numpy as np

from .base import Cancelled, TTSEngine, Voice, create_engine

log = logging.getLogger(__name__)

PRIORITY_PREVIEW = 0
PRIORITY_READER = 1
PRIORITY_EXPORT = 10


@dataclass(order=True)
class _Job:
    priority: int
    seq: int
    text: str = field(compare=False)
    voice: Voice | None = field(compare=False)
    cancel: threading.Event = field(compare=False)
    future: Future = field(compare=False)
    kind: str = field(compare=False, default="synth")  # synth | load | call
    fn: Callable | None = field(compare=False, default=None)


class TTSWorker:
    def __init__(self, engine_factory: Callable[..., TTSEngine] = create_engine):
        self._factory = engine_factory
        self._heap: list[_Job] = []
        self._cv = threading.Condition()
        self._seq = itertools.count()
        self._engine: TTSEngine | None = None
        self._engine_key: tuple | None = None
        self._wanted: tuple | None = None
        self._stop = False
        self.on_status: Callable[[str, str], None] = lambda state, msg: None  # ("loading"|"ready"|"error"|"idle", msg)
        #: True while generation for the reader is outstanding (exports may yield)
        self.busy_with: str = ""
        self._thread = threading.Thread(target=self._run, name="tts-worker", daemon=True)
        self._thread.start()

    # ---- model selection ------------------------------------------------

    def set_model(self, model_id: str, backend: str | None = None, **options) -> Future:
        """Select the model; it loads on the worker thread (returned future resolves when loaded)."""
        key = (model_id, backend, tuple(sorted(options.items())))
        self._wanted = key
        return self._submit(_Job(PRIORITY_PREVIEW - 1, next(self._seq), "", None, threading.Event(), Future(), kind="load"))

    def unload(self) -> Future:
        """Close the loaded model (e.g. before deleting its files)."""

        def close(_engine):
            return None

        self._wanted = None
        return self._submit(_Job(PRIORITY_PREVIEW - 1, next(self._seq), "", None, threading.Event(), Future(),
                                 kind="unload"))

    @property
    def engine(self) -> TTSEngine | None:
        return self._engine

    @property
    def sample_rate(self) -> int:
        return self._engine.sample_rate if self._engine else 24000

    def voices(self) -> list[Voice]:
        return self._engine.voices() if self._engine else []

    # ---- requests -------------------------------------------------------

    def synthesize(self, text: str, voice: Voice, priority: int = PRIORITY_READER,
                   cancel: threading.Event | None = None) -> Future:
        job = _Job(priority, next(self._seq), text, voice, cancel or threading.Event(), Future())
        return self._submit(job)

    def call(self, fn: Callable[[TTSEngine], object], priority: int = PRIORITY_PREVIEW) -> Future:
        """Run fn(engine) on the worker thread (e.g. to list voices after load)."""
        return self._submit(_Job(priority, next(self._seq), "", None, threading.Event(), Future(), kind="call", fn=fn))

    def pending(self, priority: int | None = None) -> int:
        with self._cv:
            return sum(1 for j in self._heap if priority is None or j.priority == priority)

    def _submit(self, job: _Job) -> Future:
        with self._cv:
            heapq.heappush(self._heap, job)
            self._cv.notify()
        return job.future

    def shutdown(self) -> None:
        with self._cv:
            self._stop = True
            for j in self._heap:
                j.cancel.set()
                j.future.cancel()
            self._heap.clear()
            self._cv.notify()
        self._thread.join(timeout=5)
        if self._engine is not None:
            self._engine.close()
            self._engine = None

    # ---- worker thread --------------------------------------------------

    def _ensure_engine(self) -> TTSEngine:
        if self._wanted is None:
            raise RuntimeError("No model selected.")
        if self._engine is not None and self._engine_key == self._wanted:
            return self._engine
        if self._engine is not None:
            self._engine.close()
            self._engine = None
        model_id, backend, options = self._wanted
        self.on_status("loading", model_id)
        engine = self._factory(model_id, backend, **dict(options))
        engine.load(lambda msg: self.on_status("loading", msg))
        self._engine, self._engine_key = engine, self._wanted
        self.on_status("ready", model_id)
        return engine

    def _run(self) -> None:
        while True:
            with self._cv:
                while not self._heap and not self._stop:
                    self._cv.wait()
                if self._stop:
                    return
                job = heapq.heappop(self._heap)
            if job.cancel.is_set() or not job.future.set_running_or_notify_cancel():
                if not job.future.done():
                    job.future.set_exception(Cancelled())
                continue
            if job.kind == "unload":
                if self._engine is not None:
                    self._engine.close()
                self._engine, self._engine_key = None, None
                self.on_status("idle", "")
                job.future.set_result(None)
                continue
            try:
                engine = self._ensure_engine()
                if job.kind == "load":
                    job.future.set_result(engine)
                elif job.kind == "call":
                    job.future.set_result(job.fn(engine))
                else:
                    self.busy_with = "reader" if job.priority <= PRIORITY_READER else "export"
                    started = time.perf_counter()
                    audio = engine.synthesize(job.text, job.voice, job.cancel)
                    audio = np.asarray(audio, dtype=np.float32).reshape(-1)
                    job.future.set_result((audio, time.perf_counter() - started))
            except Cancelled as exc:
                job.future.set_exception(exc)
            except Exception as exc:  # engine errors go to the caller, never kill the worker
                log.exception("TTS job failed")
                if job.kind == "load":
                    self.on_status("error", str(exc))
                    self._engine_key = None
                job.future.set_exception(exc)
            finally:
                self.busy_with = ""
