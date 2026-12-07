"""User voice clips for Howard cloning: load (WAV/MP3/…), trim to 5–15 s,
resample to 24 kHz mono, normalize; or record from the microphone."""

from __future__ import annotations

import re
import time
from pathlib import Path

import numpy as np

from .. import paths
from .export import write_wav

TARGET_SR = 24000
MIN_SECONDS, MAX_SECONDS = 5.0, 15.0


def _trim_silence(x: np.ndarray, sr: int, threshold: float = 0.02) -> np.ndarray:
    if x.size == 0:
        return x
    win = max(1, sr // 50)
    env = np.convolve(np.abs(x), np.ones(win) / win, mode="same")
    loud = np.nonzero(env > threshold * max(1e-6, env.max()))[0]
    if loud.size == 0:
        return x
    return x[max(0, loud[0] - win): loud[-1] + win]


def prepare(samples: np.ndarray, sr: int) -> np.ndarray:
    x = np.asarray(samples, dtype=np.float32)
    if x.ndim > 1:
        x = x.mean(axis=1)
    if sr != TARGET_SR:
        import soxr

        x = soxr.resample(x, sr, TARGET_SR).astype(np.float32)
    x = _trim_silence(x, TARGET_SR)
    x = x[: int(MAX_SECONDS * TARGET_SR)]
    peak = float(np.max(np.abs(x))) if x.size else 0.0
    if peak > 0:
        x = x * (0.9 / peak)
    return x.astype(np.float32)


def load_file(path: str | Path) -> np.ndarray:
    import soundfile as sf

    data, sr = sf.read(str(path), dtype="float32", always_2d=False)
    return prepare(data, sr)


def record(seconds: float = 10.0) -> np.ndarray:
    import sounddevice as sd

    data = sd.rec(int(seconds * TARGET_SR), samplerate=TARGET_SR, channels=1, dtype="float32")
    sd.wait()
    return prepare(data.reshape(-1), TARGET_SR)


def save_user_voice(model_id: str, name: str, samples: np.ndarray) -> Path:
    if samples.size < MIN_SECONDS * TARGET_SR * 0.6:
        raise ValueError(f"The clip is too short — use at least {int(MIN_SECONDS)} seconds of speech.")
    folder = paths.voices_dir() / model_id
    folder.mkdir(parents=True, exist_ok=True)
    slug = re.sub(r"[^A-Za-z0-9_-]+", "-", name).strip("-").lower() or "voice"
    stem = f"{slug}-{int(time.time())}"
    wav = folder / f"{stem}.wav"
    write_wav(wav, samples, TARGET_SR)
    (folder / f"{stem}.name").write_text(name, encoding="utf-8")
    return wav


def remove_user_voice(model_id: str, voice_id: str) -> None:
    stem = voice_id.split(":", 1)[-1]
    folder = paths.voices_dir() / model_id
    for ext in (".wav", ".name"):
        (folder / f"{stem}{ext}").unlink(missing_ok=True)
