import threading
import time

import numpy as np

from sarphat.audio.player import SegmentPlayer, time_stretch
from sarphat.reader import READY, ReaderModel
from sarphat.tts.worker import PRIORITY_EXPORT, PRIORITY_READER, TTSWorker

from .fakes import VOICE, FakeEngine


def make_worker(engine):
    w = TTSWorker(engine_factory=lambda *a, **k: engine)
    w.set_model("nara-mini-v1").result(5)
    return w


def test_worker_priority_and_cancel():
    eng = FakeEngine(delay=0.05)
    w = make_worker(eng)
    blocker = w.synthesize("first", VOICE, PRIORITY_EXPORT)
    time.sleep(0.01)
    export = w.synthesize("export", VOICE, PRIORITY_EXPORT)
    reader = w.synthesize("reader", VOICE, PRIORITY_READER)
    cancelled = threading.Event()
    gone = w.synthesize("gone", VOICE, PRIORITY_READER, cancelled)
    cancelled.set()
    for f in (blocker, export, reader):
        f.result(5)
    assert eng.calls.index("reader") < eng.calls.index("export")
    assert "gone" not in eng.calls
    assert gone.exception(5) is not None
    w.shutdown()


def test_worker_errors_do_not_kill_it():
    eng = FakeEngine(fail_on="bad")
    w = make_worker(eng)
    assert w.synthesize("bad", VOICE).exception(5) is not None
    audio, _ = w.synthesize("ok", VOICE).result(5)
    assert audio.size > 0
    w.shutdown()


def test_player_gapless_and_events():
    p = SegmentPlayer(24000, output="none")
    events = []
    p.on_segment_change = events.append
    p.enqueue(np.ones(100, np.float32), 0, pause_after=0)
    p.enqueue(np.full(50, 0.5, np.float32), 1, pause_after=0.001)  # 24 frames of silence
    out = p.pull(200)
    assert np.all(out[:100] == 1) and np.all(out[100:150] == 0.5) and np.all(out[150:] == 0)
    time.sleep(0.05)
    assert events == [0, 1, None]
    p.pause()
    p.enqueue(np.ones(10, np.float32), 2, 0)
    assert np.all(p.pull(10) == 0)
    p.resume()
    assert np.all(p.pull(10) == 1)
    p.close()


def test_time_stretch_changes_length_not_pitch():
    sr = 24000
    t = np.arange(sr) / sr
    tone = np.sin(2 * np.pi * 440 * t).astype(np.float32)
    fast = time_stretch(tone, 2.0)
    assert abs(fast.size - sr / 2) < sr * 0.05
    spec = np.abs(np.fft.rfft(fast[2000:8000]))
    freq = np.argmax(spec) * sr / 6000
    assert abs(freq - 440) < 15


def test_reader_generates_ahead_and_plays_to_end():
    eng = FakeEngine(delay=0.01)
    w = make_worker(eng)
    p = SegmentPlayer(24000, output="none")
    r = ReaderModel(w, p)
    r.voice = VOICE
    ended = threading.Event()
    r.on_reached_end = ended.set
    r.open("မင်္ဂလာပါ။ နေကောင်းလား။\nနောက်တစ်ပိုဒ်။", "doc")
    assert len(r.segments) >= 2
    r.start_reading(0)
    deadline = time.monotonic() + 10
    while time.monotonic() < deadline and not ended.is_set():
        p.pull(24000)  # drain one second per step, faster than real time
        time.sleep(0.01)
    assert ended.is_set()
    assert all(s.state == READY for s in r.segments)
    assert r.audio_for_export() is not None
    assert 0 < r.real_time_factor() < 1
    p.close()
    w.shutdown()


def test_reader_regenerates_on_voice_change(tmp_path):
    eng = FakeEngine()
    w = make_worker(eng)
    r = ReaderModel(w, SegmentPlayer(24000, output="none"))
    r.voice = VOICE
    r.open("တစ်။ နှစ်။", "doc")
    r.start_reading(0)
    deadline = time.monotonic() + 5
    while r.is_generating and time.monotonic() < deadline:
        time.sleep(0.01)
    r.export_wav(tmp_path / "a.wav")
    assert (tmp_path / "a.wav").stat().st_size > 1000
    r.set_voice("nara-mini-v1", VOICE)
    assert r.segments[0].state != READY or r.is_generating
    w.shutdown()
