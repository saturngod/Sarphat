"""Nara Mini v1 on ONNX Runtime (CPU), Burmese-only.

Port of the repo's `synthesize.py` per-piece loop. Pipeline per piece:
`verbalize` → names / strip or spell Latin (`latin.to_phonemes`) → vocab ids
→ encoder (durations, prosody, text) → length regulation → INT8 decoder.
"""

from __future__ import annotations

import json
import os
import re
import threading
from pathlib import Path
from typing import Callable

import numpy as np

from . import download
from .base import EngineError, Voice, check_cancel
from .catalog import ModelSpec
from .nara_frontend.latin import to_phonemes
from .nara_frontend.my_numbers import verbalize

MAX_TOKENS = 508
#: Silence Nara inserts between pieces of one segment (0.2 s).
PIECE_GAP = 4800


def split_speech(text: str, limit: int = 200) -> list[str]:
    """Nara's own splitter (kept for over-long segments)."""
    units = []
    for sentence in re.split(r"(?<=[။!?…\n])\s*", text):
        for clause in re.split(r"(?<=၊)\s*", sentence):
            while len(clause) > limit:
                cut = clause.rfind(" ", 0, limit)
                if cut <= 0:
                    cut = limit
                units.append(clause[:cut])
                clause = clause[cut:].strip()
            if clause.strip():
                units.append(clause.strip())
    pieces: list[str] = []
    current = ""
    for unit in units:
        if current and len(current) + 1 + len(unit) > limit:
            pieces.append(current)
            current = unit
        else:
            current = f"{current} {unit}".strip()
    if current:
        pieces.append(current)
    return pieces


class NaraEngine:
    backend = "onnx"

    def __init__(self, spec: ModelSpec, threads: int | None = None, english_words: str = "spell",
                 normalize_numbers: bool = True, providers: list[str] | None = None):
        self.spec = spec
        self.sample_rate = spec.sample_rate
        self.threads = threads or max(1, min(4, (os.cpu_count() or 4)))
        self.english_words = english_words
        self.normalize_numbers = normalize_numbers
        self.providers = providers or ["CPUExecutionProvider"]
        self._sessions: dict[str, tuple[object, object, dict]] = {}
        self._lock = threading.Lock()
        self._loaded = False

    def voice_dir(self, voice_id: str) -> Path:
        return download.backend_dir(self.spec.id, "onnx") / "onnx" / voice_id

    def installed_voice_ids(self) -> list[str]:
        return download.installed_groups(self.spec, "onnx")

    def load(self, progress: Callable[[str], None] = lambda _m: None) -> None:
        if not self.installed_voice_ids():
            raise EngineError("Nara Mini v1 is not downloaded yet. Download at least one voice.")
        self._loaded = True
        progress("Nara Mini ready")

    def voices(self) -> list[Voice]:
        have = set(self.installed_voice_ids())
        return [Voice(p.id, p.name, "preset") for p in self.spec.presets if p.id in have]

    def _session(self, voice_id: str):
        with self._lock:
            if voice_id in self._sessions:
                return self._sessions[voice_id]
            import onnxruntime as ort

            folder = self.voice_dir(voice_id)
            if not (folder / "encoder.onnx").exists():
                raise EngineError(f"The Nara voice {voice_id!r} is not downloaded.")
            meta = json.loads((folder / "voice.json").read_text(encoding="utf-8"))
            opts = ort.SessionOptions()
            opts.intra_op_num_threads = self.threads
            opts.inter_op_num_threads = 1
            enc = ort.InferenceSession(str(folder / "encoder.onnx"), opts, providers=self.providers)
            dec = ort.InferenceSession(str(folder / "decoder.onnx"), opts, providers=self.providers)
            # Keep only the active voice's sessions loaded.
            self._sessions = {voice_id: (enc, dec, meta)}
            return self._sessions[voice_id]

    def tokens_for(self, text: str, vocab: dict[str, int]) -> list[int]:
        chars = to_phonemes(text, self.english_words)
        return [vocab[c] for c in chars if c in vocab]

    def synthesize(self, text: str, voice: Voice, cancel: threading.Event | None = None) -> np.ndarray:
        if not self._loaded:
            self.load()
        enc, dec, meta = self._session(voice.id)
        vocab = meta["vocab"]
        centers = np.asarray(meta["centers"])
        if self.normalize_numbers:
            text = verbalize(text)
        audio: list[np.ndarray] = []
        for piece in split_speech(text):
            check_cancel(cancel)
            tokens = self.tokens_for(piece, vocab)
            if not tokens:
                continue  # e.g. only English words in skip mode
            # Over the phoneme context: halve by characters until it fits.
            chunks = [tokens]
            while any(len(c) > MAX_TOKENS for c in chunks):
                chunks = [h for c in chunks for h in ((c[: len(c) // 2], c[len(c) // 2:]) if len(c) > MAX_TOKENS else (c,))]
            for toks in chunks:
                check_cancel(cancel)
                index = int(np.argmin(np.abs(centers - len(toks))))
                style = np.asarray([meta["styles"][index]], dtype=np.float32)
                durations, prosody, encoded = enc.run(
                    ["durations", "prosody", "text"],
                    {"tokens": np.asarray([[0, *toks, 0]], dtype=np.int64), "style": style},
                )
                if durations.min() < 1 or not 1 <= durations.sum() <= 20000:
                    raise EngineError("Nara predicted an invalid duration.")
                check_cancel(cancel)
                samples = dec.run(None, {
                    "prosody": np.repeat(prosody, durations[0], axis=2),
                    "text": np.repeat(encoded, durations[0], axis=2),
                    "style": style,
                })[0].reshape(-1)
                if samples.size < 2400 or not np.isfinite(samples).all():
                    raise EngineError("Nara produced invalid audio.")
                if audio:
                    audio.append(np.zeros(PIECE_GAP, dtype=np.float32))
                audio.append(samples.astype(np.float32))
        if not audio:
            return np.zeros(0, dtype=np.float32)
        return np.clip(np.concatenate(audio), -1, 1).astype(np.float32)

    def close(self) -> None:
        with self._lock:
            self._sessions.clear()
        self._loaded = False
