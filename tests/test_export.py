import time
from pathlib import Path

import numpy as np
from mutagen.id3 import ID3

from sarphat.audio.export import ChapterMark, Tags, chapter_file_name, join, write_mp3
from sarphat.exporter import Exporter, estimate
from sarphat.library import Library
from sarphat.tts.worker import TTSWorker

from .fakes import VOICE, FakeEngine


def test_join_pauses():
    a = np.ones(10, np.float32)
    out = join([(a, 0.5), (a, 1 / 6), (a, 0.5)], 24)
    assert out.size == 10 + 12 + 10 + 4 + 10


def test_mp3_tags_and_chapters(tmp_path):
    samples = np.zeros(24000 * 2, np.float32)
    path = write_mp3(tmp_path / "x.mp3", samples, 24000,
                     Tags("အခန်း ၁", "စာအုပ်", "ဆရာ", 1, 3, comment="model", cover=(b"\x89PNG", "image/png")),
                     chapters=[ChapterMark("A", 0, 1000), ChapterMark("B", 1000, 2000)])
    tags = ID3(path)
    assert str(tags["TIT2"]) == "အခန်း ၁" and str(tags["TRCK"]) == "1/3"
    assert len(tags.getall("CHAP")) == 2 and len(tags.getall("CTOC")) == 1
    assert tags.getall("APIC")[0].mime == "image/png"


def test_chapter_file_name():
    assert chapter_file_name(2, 23, 'A/B: "C"') == "03 - A B C.mp3"
    assert chapter_file_name(0, 150, "x") == "001 - x.mp3"


def _setup(epub3):
    lib = Library()
    rec = lib.import_book(epub3)
    eng = FakeEngine()
    w = TTSWorker(engine_factory=lambda *a, **k: eng)
    w.set_model("nara-mini-v1").result(5)
    return lib, rec, eng, w


def test_export_per_chapter_resume_and_single(epub3, tmp_path):
    lib, rec, eng, w = _setup(epub3)
    exp = Exporter(lib, w)
    job = exp.enqueue(rec.id, [0, 1], tmp_path / "out", "nara-mini-v1", VOICE, "both")
    assert exp.wait(20) and job.status == "done", job.error
    folder = tmp_path / "out" / rec.title
    files = sorted(p.name for p in folder.glob("*.mp3"))
    assert files == ["01 - အခန်း ပထမ.mp3", "02 - Chapter Two.mp3", f"{rec.title}.mp3"]
    combined = ID3(folder / f"{rec.title}.mp3")
    assert [str(c.sub_frames["TIT2"]) for c in combined.getall("CHAP")] == ["အခန်း ပထမ", "Chapter Two"]
    assert exp.chapter_status(rec.id, 0) == ("done", 1.0)

    calls = len(eng.calls)
    job2 = exp.enqueue(rec.id, [0, 1], tmp_path / "out", "nara-mini-v1", VOICE, "per_chapter")
    assert exp.wait(20) and job2.status == "done"
    assert len(eng.calls) == calls  # finished chapters skipped
    w.shutdown()


def test_export_cancel_keeps_cache_for_resume(epub3, tmp_path):
    lib, rec, eng, w = _setup(epub3)
    eng.delay = 0.05
    exp = Exporter(lib, w)
    job = exp.enqueue(rec.id, [0], tmp_path / "o", "nara-mini-v1", VOICE)
    time.sleep(0.12)
    exp.cancel()
    exp.wait(5)
    assert job.status == "cancelled"
    done_before = len(eng.calls)
    eng.delay = 0
    job2 = exp.enqueue(rec.id, [0], tmp_path / "o", "nara-mini-v1", VOICE)
    assert exp.wait(10) and job2.status == "done"
    segments_total = len(eng.calls)
    assert segments_total - done_before < segments_total  # cached segments not regenerated
    w.shutdown()


def test_export_pauses_while_reader_plays(epub3, tmp_path):
    lib, rec, eng, w = _setup(epub3)
    playing = {"v": True}
    exp = Exporter(lib, w, reader_playing=lambda: playing["v"])
    job = exp.enqueue(rec.id, [1], tmp_path / "o", "nara-mini-v1", VOICE)
    time.sleep(0.3)
    assert eng.calls == []
    playing["v"] = False
    assert exp.wait(10) and job.status == "done"
    w.shutdown()


def test_estimate(epub3):
    lib = Library()
    rec = lib.import_book(epub3)
    e = estimate(lib, rec.id, [0, 1], "nara-mini-v1")
    assert e["chapters"] == 2 and e["audio_seconds"] > 0 and e["bytes"] > 0


def test_export_waits_only_while_reader_plays(epub3, tmp_path):
    """In "pause" mode the export holds while the reader is audible, says so on
    the job, and carries on as soon as playback stops."""
    lib, rec, eng, w = _setup(epub3)
    playing = {"on": True}
    exp = Exporter(lib, w, reader_playing=lambda: playing["on"], while_playing=lambda: "pause")
    seen_waiting = []
    exp.on_change = lambda job: seen_waiting.append(job.waiting_for_reader)
    job = exp.enqueue(rec.id, [0], tmp_path / "out", "nara-mini-v1", VOICE, "per_chapter")
    deadline = time.monotonic() + 5
    while not job.waiting_for_reader and time.monotonic() < deadline:
        time.sleep(0.05)
    assert job.waiting_for_reader and job.progress == 0
    playing["on"] = False
    assert exp.wait(20) and job.status == "done", job.error
    assert not job.waiting_for_reader and True in seen_waiting
