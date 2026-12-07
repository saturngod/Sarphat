"""Howard 0.6B GGUF via the pinned qwentts.cpp build (subprocesses).

Preferred path: `sarphat-tts-server` (native/qwentts/), a resident process that
loads the model once and serves one segment per stdin line, so each segment
costs only generation time. Cancellation is cooperative (a cancel line, polled
every ~83 ms frame) with a kill if the server does not answer in time.

Fallback: the stock `qwen-tts` CLI once per segment (text on stdin, WAV out),
which reloads the model every call. Used when the server binary is missing,
fails to start, or SARPHAT_GGUF_RESIDENT=0.

Both are built by `scripts/build_qwentts.py` at the pinned commit and bundled
in packaged builds (`bin/` next to the app; SARPHAT_QWENTTS /
SARPHAT_QWENTTS_SERVER override the paths).
"""

from __future__ import annotations

import itertools
import os
import queue
import shutil
import subprocess
import sys
import tempfile
import threading
import time
import wave
from collections import deque
from pathlib import Path
from typing import Callable

import numpy as np

from . import download
from .base import Cancelled, EngineError, Voice, check_cancel, user_voices
from .catalog import ModelSpec

_EXT = ".exe" if sys.platform == "win32" else ""
EXE = "qwen-tts" + _EXT
SERVER_EXE = "sarphat-tts-server" + _EXT
SAMPLING_ARGS = ["--temp", "0.65", "--top-p", "0.90", "--rep-pen", "1.05", "--sub-temp", "0.15", "--max-new", "340"]
_NO_WINDOW = subprocess.CREATE_NO_WINDOW if sys.platform == "win32" else 0


def _candidates(exe: str = EXE, env: str = "SARPHAT_QWENTTS") -> list[Path]:
    out: list[Path] = []
    if override := os.environ.get(env):
        out.append(Path(override))
    here = Path(__file__).resolve()
    roots = [here.parents[2], Path(getattr(sys, "_MEIPASS", here.parents[2]))]
    for root in roots:
        out += [root / "bin" / exe, root / "vendor" / "qwentts.cpp" / "build" / "bin" / exe,
                root / "vendor" / "qwentts.cpp" / "build" / exe]
    if which := shutil.which(exe):
        out.append(Path(which))
    return out


def _first_executable(paths: list[Path]) -> Path | None:
    return next((p for p in paths if p.is_file() and os.access(p, os.X_OK)), None)


def find_binary() -> Path | None:
    return _first_executable(_candidates())


def find_server() -> Path | None:
    if os.environ.get("SARPHAT_GGUF_RESIDENT", "1") == "0":
        return None
    return _first_executable(_candidates(SERVER_EXE, "SARPHAT_QWENTTS_SERVER"))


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


class ServerError(EngineError):
    """The resident server died or could not start; the CLI path still may work."""


class ResidentServer:
    """One `sarphat-tts-server` process with the model loaded (protocol in
    native/qwentts/sarphat-tts-server.cpp). Not thread-safe: the engine lock
    serializes requests; `kill` may be called from any thread."""

    START_TIMEOUT = 180.0
    CANCEL_GRACE = 5.0

    def __init__(self, cmd: list[str]):
        self.cmd = cmd
        self._ids = itertools.count(1)
        self._lines: queue.Queue[str | None] = queue.Queue()
        self._stderr: deque[str] = deque(maxlen=40)
        self._tmp = Path(tempfile.mkdtemp(prefix="sarphat-gguf-"))
        self.proc = subprocess.Popen(
            cmd, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE, creationflags=_NO_WINDOW,
        )
        threading.Thread(target=self._pump_stdout, daemon=True).start()
        threading.Thread(target=self._pump_stderr, daemon=True).start()
        self.sample_rate = 24000
        line = self._next_line(self.START_TIMEOUT, None)
        if line is None or not line.startswith("READY"):
            self.kill()
            raise ServerError(f"sarphat-tts-server did not start: {self.stderr_tail()}")
        parts = line.split("\t")
        if len(parts) > 1 and parts[1].isdigit():
            self.sample_rate = int(parts[1])

    def _pump_stdout(self) -> None:
        assert self.proc.stdout is not None
        for raw in self.proc.stdout:
            self._lines.put(raw.decode("utf-8", "replace").rstrip("\r\n"))
        self._lines.put(None)

    def _pump_stderr(self) -> None:
        assert self.proc.stderr is not None
        for raw in self.proc.stderr:
            self._stderr.append(raw.decode("utf-8", "replace").rstrip())

    def stderr_tail(self) -> str:
        return " | ".join(list(self._stderr)[-6:])[-400:]

    def alive(self) -> bool:
        return self.proc.poll() is None

    def _next_line(self, timeout: float, cancel: threading.Event | None) -> str | None:
        """Next stdout line; None on EOF/timeout. Returns "" early when cancel is set."""
        deadline = time.monotonic() + timeout
        while True:
            if cancel is not None and cancel.is_set():
                return ""
            left = deadline - time.monotonic()
            if left <= 0:
                return None
            try:
                return self._lines.get(timeout=min(0.1, left))
            except queue.Empty:
                continue

    def _send(self, line: str) -> None:
        assert self.proc.stdin is not None
        try:
            self.proc.stdin.write((line + "\n").encode("utf-8"))
            self.proc.stdin.flush()
        except (BrokenPipeError, OSError, ValueError) as e:
            raise ServerError(f"sarphat-tts-server is gone: {self.stderr_tail() or e}") from e

    def synthesize(self, text: str, ref_wav: Path, seed: int | None, cancel: threading.Event | None) -> tuple[np.ndarray, int]:
        rid = str(next(self._ids))
        out = self._tmp / f"{rid}.f32"
        clean = " ".join(text.replace("\t", " ").split())
        self._send("\t".join(["S", rid, str(-1 if seed is None else seed), str(ref_wav), str(out), clean]))
        cancelled = False
        deadline = None
        try:
            while True:
                if cancelled:
                    line = self._next_line(max(0.0, deadline - time.monotonic()), None)
                    if line is None:  # no answer to the cancel: drop the process
                        self.kill()
                        raise Cancelled()
                else:
                    line = self._next_line(3600.0, cancel)
                    if line == "":
                        cancelled = True
                        deadline = time.monotonic() + self.CANCEL_GRACE
                        try:
                            self._send(f"C\t{rid}")
                        except ServerError:
                            raise Cancelled() from None
                        continue
                    if line is None:
                        self.kill()
                        raise ServerError(f"sarphat-tts-server stopped: {self.stderr_tail()}")
                parts = line.split("\t", 2)
                if len(parts) < 2 or parts[1] != rid:
                    continue  # stale reply to an earlier request
                if cancelled:
                    raise Cancelled()
                if parts[0] == "OK":
                    data = np.fromfile(out, dtype="<f4").astype(np.float32)
                    return data, self.sample_rate
                if parts[0] == "CANCELLED":
                    raise Cancelled()
                raise EngineError(f"qwen-tts failed: {parts[2] if len(parts) > 2 else line}")
        finally:
            out.unlink(missing_ok=True)

    def kill(self) -> None:
        if self.proc.poll() is None:
            self.proc.kill()
            try:
                self.proc.wait(timeout=5)
            except subprocess.TimeoutExpired:
                pass
        shutil.rmtree(self._tmp, ignore_errors=True)

    def close(self) -> None:
        if self.proc.poll() is None:
            try:
                self._send("Q")
                assert self.proc.stdin is not None
                self.proc.stdin.close()
                self.proc.wait(timeout=3)
            except (ServerError, OSError, subprocess.TimeoutExpired):
                pass
        self.kill()


class HowardGGUFEngine:
    backend = "gguf"

    def __init__(self, spec: ModelSpec, quant: str = "Q8_0", seed: int | None = None, extra_args: list[str] | None = None):
        self.spec = spec
        self.sample_rate = spec.sample_rate
        self.quant = quant
        self.seed = seed
        self.extra_args = extra_args or []
        self._binary: Path | None = None
        self._server_bin: Path | None = None
        self._server: ResidentServer | None = None
        self._server_failed = False  # startup failed once: stay on the CLI path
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
        self._server_bin = find_server()
        if self._binary is None and self._server_bin is None:
            raise EngineError("The qwen-tts runtime for Howard GGUF is not installed.")
        if not self.model_path().exists() or not self.codec_path().exists():
            raise EngineError("Howard 0.6B (GGUF) is not downloaded yet.")
        if self._server_bin is not None and not self._server_failed:
            progress("Loading Howard (GGUF)…")
            self._ensure_server()
        progress("Howard (GGUF) ready")

    def voices(self) -> list[Voice]:
        out = [
            Voice(p.id, p.name, "reference", ref_audio=self.root / p.file)
            for p in self.spec.presets
            if (self.root / p.file).exists()
        ]
        return out + user_voices(self.spec.id)

    def command(self, ref_wav: Path, out_wav: Path) -> list[str]:
        """Per-call CLI invocation (fallback path)."""
        cmd = [
            str(self._binary), "--model", str(self.model_path()), "--codec", str(self.codec_path()),
            "--ref-wav", str(ref_wav), "--lang", "auto", *SAMPLING_ARGS, "-o", str(out_wav),
        ]
        if self.seed is not None:
            cmd += ["--seed", str(self.seed)]
        return cmd + self.extra_args

    def server_command(self) -> list[str]:
        """Resident server invocation; the seed travels with each request."""
        return [
            str(self._server_bin), "--model", str(self.model_path()), "--codec", str(self.codec_path()),
            "--lang", "auto", *SAMPLING_ARGS, *self.extra_args,
        ]

    def _ensure_server(self) -> ResidentServer | None:
        if self._server_bin is None or self._server_failed:
            return None
        cmd = self.server_command()
        if self._server is not None and (not self._server.alive() or self._server.cmd != cmd):
            self._server.close()
            self._server = None
        if self._server is None:
            try:
                self._server = ResidentServer(cmd)
            except (ServerError, OSError) as e:
                self._server_failed = self._binary is not None
                if not self._server_failed:
                    raise EngineError(str(e)) from e
                return None
        return self._server

    def synthesize(self, text: str, voice: Voice, cancel: threading.Event | None = None) -> np.ndarray:
        with self._lock:
            check_cancel(cancel)
            if self._binary is None and self._server_bin is None:
                self.load()
            if voice.ref_audio is None or not Path(voice.ref_audio).exists():
                raise EngineError(f"Reference clip for voice {voice.name!r} is missing.")
            samples: np.ndarray | None = None
            sr = self.sample_rate
            server = self._ensure_server()
            if server is not None:
                try:
                    samples, sr = server.synthesize(text, Path(voice.ref_audio), self.seed, cancel)
                except ServerError:
                    # Crashed mid-request: drop it (restarted next call) and use the CLI for this one.
                    self._server = None
                    if self._binary is None:
                        raise
            if samples is None:
                samples, sr = self._synthesize_cli(text, Path(voice.ref_audio), cancel)
            if sr != self.sample_rate:
                import soxr

                samples = soxr.resample(samples, sr, self.sample_rate).astype(np.float32)
            return samples

    def _synthesize_cli(self, text: str, ref_wav: Path, cancel: threading.Event | None) -> tuple[np.ndarray, int]:
        with tempfile.TemporaryDirectory(prefix="sarphat-gguf-") as tmp:
            out = Path(tmp) / "out.wav"
            self._proc = subprocess.Popen(
                self.command(ref_wav, out), stdin=subprocess.PIPE,
                stdout=subprocess.PIPE, stderr=subprocess.PIPE, creationflags=_NO_WINDOW,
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
            return read_wav(out)

    def close(self) -> None:
        proc = self._proc
        if proc is not None:
            proc.kill()
        server, self._server = self._server, None
        if server is not None:
            if self._lock.acquire(blocking=False):  # idle: shut down cleanly
                try:
                    server.close()
                finally:
                    self._lock.release()
            else:  # mid-request on another thread
                server.kill()
