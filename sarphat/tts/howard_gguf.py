"""Howard 0.6B GGUF via the pinned qwentts.cpp `qwen-tts` CLI (subprocess).

Step one of the plan: drive the CLI per segment (text on stdin, WAV out). The
CLI reloads the model each call, which costs a few seconds; a resident binding
is step two. Built by `scripts/build_qwentts.py` at the pinned commit and
bundled in packaged builds (`bin/` next to the app, or SARPHAT_QWENTTS).
"""

from __future__ import annotations

import os
import shutil
import subprocess
import sys
import tempfile
import threading
import wave
from pathlib import Path
from typing import Callable

import numpy as np

from . import download
from .base import Cancelled, EngineError, Voice, check_cancel, user_voices
from .catalog import ModelSpec

EXE = "qwen-tts.exe" if sys.platform == "win32" else "qwen-tts"


def _candidates() -> list[Path]:
    out: list[Path] = []
    if env := os.environ.get("SARPHAT_QWENTTS"):
        out.append(Path(env))
    here = Path(__file__).resolve()
    roots = [here.parents[2], Path(getattr(sys, "_MEIPASS", here.parents[2]))]
    for root in roots:
        out += [root / "bin" / EXE, root / "vendor" / "qwentts.cpp" / "build" / "bin" / EXE,
                root / "vendor" / "qwentts.cpp" / "build" / EXE]
    if which := shutil.which(EXE):
        out.append(Path(which))
    return out


def find_binary() -> Path | None:
    return next((p for p in _candidates() if p.is_file() and os.access(p, os.X_OK)), None)


def read_wav(path: Path) -> tuple[np.ndarray, int]:
    with wave.open(str(path), "rb") as w:
        sr, ch, width, n = w.getframerate(), w.getnchannels(), w.getsampwidth(), w.getnframes()
        raw = w.readframes(n)
    if width == 2:
        data = np.frombuffer(raw, dtype="<i2").astype(np.float32) / 32768.0
    elif width == 4:
        data = np.frombuffer(raw, dtype="<i4").astype(np.float32) / 2147483648.0
    else:
        raise EngineError(f"Unsupported WAV sample width {width}")
    if ch > 1:
        data = data.reshape(-1, ch).mean(axis=1)
    return data.astype(np.float32), sr


class HowardGGUFEngine:
    backend = "gguf"

    def __init__(self, spec: ModelSpec, quant: str = "Q8_0", seed: int | None = None, extra_args: list[str] | None = None):
        self.spec = spec
        self.sample_rate = spec.sample_rate
        self.quant = quant
        self.seed = seed
        self.extra_args = extra_args or []
        self._binary: Path | None = None
        self._lock = threading.Lock()
        self._proc: subprocess.Popen | None = None

    @property
    def root(self) -> Path:
        return download.backend_dir(self.spec.id, "gguf")

    def model_path(self) -> Path:
        have = download.installed_groups(self.spec, "gguf")
        quant = self.quant if self.quant in have else (have[0] if have else self.quant)
        return self.root / "gguf" / f"Howard-0.6B-{quant}.gguf"

    def codec_path(self) -> Path:
        return self.root / "gguf" / "Howard-12Hz-codec-Q8_0.gguf"

    def load(self, progress: Callable[[str], None] = lambda _m: None) -> None:
        self._binary = find_binary()
        if self._binary is None:
            raise EngineError("The qwen-tts runtime for Howard GGUF is not installed.")
        if not self.model_path().exists() or not self.codec_path().exists():
            raise EngineError("Howard 0.6B (GGUF) is not downloaded yet.")
        progress("Howard (GGUF) ready")

    def voices(self) -> list[Voice]:
        out = [
            Voice(p.id, p.name, "reference", ref_audio=self.root / p.file)
            for p in self.spec.presets
            if (self.root / p.file).exists()
        ]
        return out + user_voices(self.spec.id)

    def command(self, ref_wav: Path, out_wav: Path) -> list[str]:
        cmd = [
            str(self._binary), "--model", str(self.model_path()), "--codec", str(self.codec_path()),
            "--ref-wav", str(ref_wav), "--lang", "auto",
            "--temp", "0.65", "--top-p", "0.90", "--rep-pen", "1.05", "--sub-temp", "0.15",
            "--max-new", "340", "-o", str(out_wav),
        ]
        if self.seed is not None:
            cmd += ["--seed", str(self.seed)]
        return cmd + self.extra_args

    def synthesize(self, text: str, voice: Voice, cancel: threading.Event | None = None) -> np.ndarray:
        with self._lock:
            check_cancel(cancel)
            if self._binary is None:
                self.load()
            if voice.ref_audio is None or not Path(voice.ref_audio).exists():
                raise EngineError(f"Reference clip for voice {voice.name!r} is missing.")
            with tempfile.TemporaryDirectory(prefix="sarphat-gguf-") as tmp:
                out = Path(tmp) / "out.wav"
                flags = subprocess.CREATE_NO_WINDOW if sys.platform == "win32" else 0
                self._proc = subprocess.Popen(
                    self.command(Path(voice.ref_audio), out), stdin=subprocess.PIPE,
                    stdout=subprocess.PIPE, stderr=subprocess.PIPE, creationflags=flags,
                )
                try:
                    assert self._proc.stdin is not None
                    self._proc.stdin.write(text.encode("utf-8"))
                    self._proc.stdin.close()
                    while True:
                        try:
                            self._proc.wait(timeout=0.2)
                            break
                        except subprocess.TimeoutExpired:
                            if cancel is not None and cancel.is_set():
                                self._proc.kill()
                                self._proc.wait()
                                raise Cancelled()
                    err = self._proc.stderr.read().decode("utf-8", "replace") if self._proc.stderr else ""
                    if self._proc.returncode != 0 or not out.exists():
                        raise EngineError(f"qwen-tts failed ({self._proc.returncode}): {err.strip()[-400:]}")
                finally:
                    self._proc = None
                samples, sr = read_wav(out)
            if sr != self.sample_rate:
                import soxr

                samples = soxr.resample(samples, sr, self.sample_rate).astype(np.float32)
            return samples

    def close(self) -> None:
        proc = self._proc
        if proc is not None:
            proc.kill()
