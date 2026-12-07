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


def _convert_to_wav(src: Path, dst: Path) -> bool:
    """Decode formats libsndfile can't read (m4a/AAC, ...) with a system tool:
    afconvert ships with macOS; ffmpeg is used anywhere it is on PATH."""
    import shutil
    import subprocess
    import sys

    commands = []
    if sys.platform == "darwin" and shutil.which("afconvert"):
        commands.append(["afconvert", "-f", "WAVE", "-d", "LEI16", str(src), str(dst)])
    if ffmpeg := shutil.which("ffmpeg"):
        commands.append([ffmpeg, "-nostdin", "-loglevel", "error", "-y", "-i", str(src), "-ac", "1", str(dst)])
    for cmd in commands:
        try:
            subprocess.run(cmd, check=True, capture_output=True, timeout=120)
            return True
        except (OSError, subprocess.SubprocessError):
            continue
    return False


def load_file(path: str | Path) -> np.ndarray:
    import tempfile

    import soundfile as sf

    path = Path(path)
    try:
        data, sr = sf.read(str(path), dtype="float32", always_2d=False)
    except sf.LibsndfileError:
        with tempfile.TemporaryDirectory() as tmp:
            wav = Path(tmp) / "clip.wav"
            if not _convert_to_wav(path, wav):
                raise ValueError(
                    f"Can't read {path.name}. Use a WAV, MP3, FLAC or OGG file, "
                    "or install ffmpeg to open other formats."
                ) from None
            data, sr = sf.read(str(wav), dtype="float32", always_2d=False)
    return prepare(data, sr)


# Passages to read aloud while recording: plain everyday Burmese, about 10 s each.
# One sentence per line: Qt can't find Burmese word boundaries, so the UI shows
# these lines as given instead of wrapping them mid-word.
READING_PASSAGES = (
    "ဒီနေ့ ရာသီဥတု သာယာပါတယ်။\n"
    "စာအုပ်ဖတ်ရတာ စိတ်ချမ်းသာစရာ ကောင်းပါတယ်။\n"
    "ကိုယ့်အသံနဲ့ ပုံပြင်တွေ ပြန်ဖတ်ပြနိုင်ဖို့\n"
    "အခု အသံသွင်းနေပါတယ်။",
    "မနက်စောစော လမ်းလျှောက်ရတာ\n"
    "ကျန်းမာရေးအတွက် ကောင်းပါတယ်။\n"
    "လမ်းဘေးမှာ ပန်းပင်တွေ ပွင့်နေပြီး\n"
    "လေညင်းလေးလည်း တိုက်နေပါတယ်။",
    "ညနေခင်းမှာ မိသားစုနဲ့ အတူ\n"
    "ထမင်းစားရတာ ပျော်စရာပါ။\n"
    "ပြီးရင် လက်ဖက်ရည်သောက်ရင်း\n"
    "နေ့စဉ်ဖြစ်ရပ်တွေကို ပြောကြပါတယ်။",
)


def input_devices(refresh: bool = False) -> tuple[list[str], str]:
    """Names of the microphones (including virtual ones such as Krisp), and the
    system default's name. Only one host API is listed so Windows doesn't show
    every microphone three times. refresh re-scans so newly plugged devices
    appear; only call it while nothing is recording."""
    import sounddevice as sd

    if refresh:
        try:
            sd._terminate()
            sd._initialize()
        except Exception:
            pass
    try:
        default = sd.query_devices(kind="input")
    except Exception:
        default = None
    host = default["hostapi"] if default else None
    names: list[str] = []
    for dev in sd.query_devices():
        if dev["max_input_channels"] > 0 and (host is None or dev["hostapi"] == host) and dev["name"] not in names:
            names.append(dev["name"])
    return names, (default["name"] if default else "")


def _find_input(name: str):
    """Device index for a microphone name, or None for the system default."""
    if not name:
        return None
    import sounddevice as sd

    for i, dev in enumerate(sd.query_devices()):
        if dev["name"] == name and dev["max_input_channels"] > 0:
            return i
    return None  # unplugged: use the default


class Recorder:
    """Microphone capture at the device's own sample rate (Mac microphones reject
    24 kHz), with a live level for the UI. Resampled and cleaned up by prepare()."""

    def __init__(self, max_seconds: float = MAX_SECONDS, device: str = ""):
        self.max_seconds = max_seconds
        self.device = device  # microphone name; "" = system default
        self.level = 0.0  # recent peak, 0..1
        self._chunks: list[np.ndarray] = []
        self._frames = 0
        self._stream = None
        self.sample_rate = 0
        self.error = ""

    @property
    def seconds(self) -> float:
        return self._frames / self.sample_rate if self.sample_rate else 0.0

    @property
    def active(self) -> bool:
        return self._stream is not None

    def start(self) -> None:
        import sounddevice as sd

        index = _find_input(self.device)
        dev = sd.query_devices(index) if index is not None else sd.query_devices(kind="input")
        self.sample_rate = int(dev["default_samplerate"]) or 48000

        def callback(indata, frames, _time, status):  # audio thread
            mono = indata[:, 0].copy()
            self._chunks.append(mono)
            self._frames += frames
            self.level = float(np.max(np.abs(mono))) if mono.size else 0.0

        self._stream = sd.InputStream(device=index, samplerate=self.sample_rate, channels=1, dtype="float32", callback=callback)
        self._stream.start()

    def stop(self) -> np.ndarray:
        """Stop and return the raw take (device rate)."""
        if self._stream is not None:
            try:
                self._stream.stop()
                self._stream.close()
            finally:
                self._stream = None
        return np.concatenate(self._chunks) if self._chunks else np.zeros(0, np.float32)

    def finish(self) -> np.ndarray:
        """Stop and return the clip ready for save_user_voice()."""
        raw = self.stop()
        return prepare(raw, self.sample_rate)


def record(seconds: float = 10.0) -> np.ndarray:
    """Blocking capture (CLI)."""
    rec = Recorder()
    rec.start()
    time.sleep(seconds)
    return rec.finish()


def save_user_voice(model_id: str, name: str, samples: np.ndarray, transcript: str = "") -> Path:
    if samples.size < MIN_SECONDS * TARGET_SR * 0.6:
        raise ValueError(f"The clip is too short — use at least {int(MIN_SECONDS)} seconds of speech.")
    folder = paths.voices_dir() / model_id
    folder.mkdir(parents=True, exist_ok=True)
    slug = re.sub(r"[^A-Za-z0-9_-]+", "-", name).strip("-").lower() or "voice"
    stem = f"{slug}-{int(time.time())}"
    wav = folder / f"{stem}.wav"
    write_wav(wav, samples, TARGET_SR)
    (folder / f"{stem}.name").write_text(name, encoding="utf-8")
    if transcript:
        # What was read aloud. Kept for transcript-guided cloning; not passed to
        # the model yet, since a trimmed take may not match it exactly.
        (folder / f"{stem}.txt").write_text(" ".join(transcript.split()), encoding="utf-8")
    return wav


def remove_user_voice(model_id: str, voice_id: str) -> None:
    stem = voice_id.split(":", 1)[-1]
    folder = paths.voices_dir() / model_id
    for ext in (".wav", ".name", ".txt"):
        (folder / f"{stem}{ext}").unlink(missing_ok=True)
