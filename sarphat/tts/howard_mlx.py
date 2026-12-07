"""Howard 0.6B (Qwen3-TTS fine-tune) on MLX via mlx-audio — Apple silicon only.

Same sampling as the Swift app / Howard Space: temperature 0.65, top-p 0.90,
repetition penalty 1.05, max 340 tokens. The reference clip is used as a
speaker embedding only (x-vector mode), so no transcript is needed.
"""

from __future__ import annotations

import threading
from pathlib import Path
from typing import Callable

import numpy as np

from . import download
from .base import EngineError, Voice, check_cancel, user_voices
from .catalog import ModelSpec

PARAMS = dict(temperature=0.65, top_p=0.90, repetition_penalty=1.05, max_tokens=340)


class HowardMLXEngine:
    backend = "mlx"

    def __init__(self, spec: ModelSpec, seed: int | None = None):
        self.spec = spec
        self.sample_rate = spec.sample_rate
        self.seed = seed
        self._model = None
        self._refs: dict[str, object] = {}
        self._lock = threading.Lock()

    @property
    def root(self) -> Path:
        return download.backend_dir(self.spec.id, "mlx")

    def load(self, progress: Callable[[str], None] = lambda _m: None) -> None:
        if self._model is not None:
            return
        if not download.is_installed(self.spec, "mlx"):
            raise EngineError("Howard 0.6B (MLX) is not downloaded yet.")
        progress("Loading Howard…")
        from mlx_audio.tts.utils import load_model

        self._model = load_model(self.root / "mlx")
        self.sample_rate = int(getattr(self._model, "sample_rate", self.spec.sample_rate))
        progress("Howard ready")

    def voices(self) -> list[Voice]:
        out = [
            Voice(p.id, p.name, "reference", ref_audio=self.root / p.file)
            for p in self.spec.presets
            if (self.root / p.file).exists()
        ]
        return out + user_voices(self.spec.id)

    def _ref(self, voice: Voice):
        # Reference audio loaded once per voice (the x-vector itself is cheap).
        if voice.id not in self._refs:
            if voice.ref_audio is None or not Path(voice.ref_audio).exists():
                raise EngineError(f"Reference clip for voice {voice.name!r} is missing.")
            from mlx_audio.utils import load_audio

            self._refs[voice.id] = load_audio(str(voice.ref_audio), sample_rate=self.sample_rate)
        return self._refs[voice.id]

    def synthesize(self, text: str, voice: Voice, cancel: threading.Event | None = None) -> np.ndarray:
        with self._lock:  # one generation at a time — concurrent MLX generations crash
            check_cancel(cancel)
            if self._model is None:
                self.load()
            import mlx.core as mx

            if self.seed is not None:
                mx.random.seed(self.seed)
            ref = self._ref(voice)
            chunks: list[np.ndarray] = []
            try:
                for result in self._model.generate(
                    text=text, ref_audio=ref, ref_text=voice.ref_text, lang_code="auto",
                    split_pattern="", verbose=False, **PARAMS,
                ):
                    chunks.append(np.asarray(result.audio, dtype=np.float32).reshape(-1))
                    check_cancel(cancel)
            finally:
                try:
                    mx.clear_cache()
                except AttributeError:  # older mlx
                    mx.metal.clear_cache()
            if not chunks:
                raise EngineError("Howard produced no audio.")
            return np.concatenate(chunks)

    def close(self) -> None:
        self._model = None
        self._refs.clear()
        try:
            import mlx.core as mx

            mx.clear_cache()
        except Exception:
            pass
