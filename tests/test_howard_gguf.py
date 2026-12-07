"""ResidentServer protocol against a fake `sarphat-tts-server` (no model needed)."""

from __future__ import annotations

import sys
import threading
import time
from pathlib import Path

import numpy as np
import pytest

from sarphat.tts.base import Cancelled, EngineError
from sarphat.tts.howard_gguf import ResidentServer, ServerError

FAKE = r'''
import sys, threading, time
import numpy as np
cancel = set()
reqs = []
lock = threading.Condition()
def reader():
    for line in sys.stdin:
        f = line.rstrip("\n").split("\t")
        with lock:
            if f[0] == "C":
                cancel.add(f[1])
            else:
                reqs.append(f)
            lock.notify_all()
    with lock:
        reqs.append(["Q"]); lock.notify_all()
threading.Thread(target=reader, daemon=True).start()
print("READY\t24000", flush=True)
while True:
    with lock:
        lock.wait_for(lambda: reqs)
        f = reqs.pop(0)
    if f[0] == "Q":
        break
    _, rid, seed, ref, out, text = f
    if text == "crash":
        sys.exit(3)
    if text == "fail":
        print(f"ERR\t{rid}\tboom", flush=True); continue
    if text == "slow":
        while rid not in cancel:
            time.sleep(0.02)
        print(f"CANCELLED\t{rid}", flush=True); continue
    np.full(len(text), float(seed), dtype="<f4").tofile(out)
    print(f"OK\t{rid}\t{len(text)}", flush=True)
'''


@pytest.fixture
def server(tmp_path: Path):
    script = tmp_path / "fake_server.py"
    script.write_text(FAKE)
    srv = ResidentServer([sys.executable, str(script)])
    yield srv
    srv.close()


def test_synthesize_roundtrip(server: ResidentServer, tmp_path: Path):
    data, sr = server.synthesize("hello\tworld\nx", tmp_path / "ref.wav", 7, None)
    assert sr == 24000
    assert data.dtype == np.float32
    assert data.size == len("hello world x") and np.all(data == 7)
    data, _ = server.synthesize("ab", tmp_path / "ref.wav", None, None)
    assert np.all(data == -1)


def test_error_keeps_server(server: ResidentServer, tmp_path: Path):
    with pytest.raises(EngineError, match="boom"):
        server.synthesize("fail", tmp_path / "ref.wav", 1, None)
    assert server.alive()
    assert server.synthesize("ok", tmp_path / "ref.wav", 1, None)[0].size == 2


def test_cooperative_cancel(server: ResidentServer, tmp_path: Path):
    ev = threading.Event()
    threading.Timer(0.2, ev.set).start()
    t = time.monotonic()
    with pytest.raises(Cancelled):
        server.synthesize("slow", tmp_path / "ref.wav", 1, ev)
    assert time.monotonic() - t < 3
    assert server.alive()
    assert server.synthesize("next", tmp_path / "ref.wav", 2, None)[0].size == 4


def test_crash_raises_server_error(server: ResidentServer, tmp_path: Path):
    with pytest.raises(ServerError):
        server.synthesize("crash", tmp_path / "ref.wav", 1, None)
    assert not server.alive()


def test_startup_failure(tmp_path: Path):
    with pytest.raises(ServerError):
        ResidentServer([sys.executable, "-c", "import sys; sys.exit(2)"])
