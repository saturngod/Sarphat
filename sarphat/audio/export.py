"""Join segments with pauses, encode MP3 (lameenc), tag ID3 (mutagen), write WAV."""

from __future__ import annotations

import os
import re
import tempfile
import wave
from dataclasses import dataclass, field
from pathlib import Path
from typing import Iterable

import numpy as np


@dataclass
class Tags:
    title: str
    album: str = ""
    artist: str = ""
    track: int = 0
    track_count: int = 0
    comment: str = ""
    cover: tuple[bytes, str] | None = None  # (bytes, mime)
    genre: str = "Audiobook"


@dataclass
class ChapterMark:
    title: str
    start_ms: int
    end_ms: int


def join(pieces: Iterable[tuple[np.ndarray, float]], sample_rate: int) -> np.ndarray:
    """Concatenate (samples, pause_after seconds) pieces; no trailing pause."""
    out: list[np.ndarray] = []
    pending_pause = 0
    for samples, pause in pieces:
        if out and pending_pause:
            out.append(np.zeros(pending_pause, dtype=np.float32))
        out.append(np.asarray(samples, dtype=np.float32).reshape(-1))
        pending_pause = int(round(pause * sample_rate))
    return np.concatenate(out) if out else np.zeros(0, dtype=np.float32)


def to_pcm16(samples: np.ndarray) -> bytes:
    return (np.clip(samples, -1.0, 1.0) * 32767.0).astype("<i2").tobytes()


def write_wav(path: Path, samples: np.ndarray, sample_rate: int) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    with wave.open(str(path), "wb") as w:
        w.setnchannels(1)
        w.setsampwidth(2)
        w.setframerate(sample_rate)
        w.writeframes(to_pcm16(samples))


class MP3Writer:
    """Streaming LAME encoder: feed chunks, then finish() to a file atomically."""

    def __init__(self, destination: Path, sample_rate: int, bitrate: int = 64):
        import lameenc

        self.destination = Path(destination)
        self.sample_rate = sample_rate
        self.enc = lameenc.Encoder()
        self.enc.set_bit_rate(int(bitrate))
        self.enc.set_in_sample_rate(sample_rate)
        self.enc.set_channels(1)
        self.enc.set_quality(2)
        self.destination.parent.mkdir(parents=True, exist_ok=True)
        fd, tmp = tempfile.mkstemp(dir=self.destination.parent, prefix=".sarphat-", suffix=".mp3.part")
        self._tmp = Path(tmp)
        self._fh = os.fdopen(fd, "wb")
        self.frames = 0

    def write(self, samples: np.ndarray) -> None:
        if samples.size:
            self._fh.write(self.enc.encode(to_pcm16(samples)))
            self.frames += samples.size

    @property
    def duration_ms(self) -> int:
        return int(self.frames * 1000 / self.sample_rate)

    def finish(self, tags: Tags | None = None, chapters: list[ChapterMark] | None = None) -> Path:
        self._fh.write(self.enc.flush())
        self._fh.close()
        if tags is not None:
            write_tags(self._tmp, tags, chapters)
        umask = os.umask(0)
        os.umask(umask)
        os.chmod(self._tmp, 0o666 & ~umask)  # mkstemp creates 0600
        os.replace(self._tmp, self.destination)
        return self.destination

    def abort(self) -> None:
        try:
            self._fh.close()
        finally:
            self._tmp.unlink(missing_ok=True)


def write_mp3(destination: Path, samples: np.ndarray, sample_rate: int, tags: Tags | None = None,
              bitrate: int = 64, chapters: list[ChapterMark] | None = None) -> Path:
    w = MP3Writer(destination, sample_rate, bitrate)
    try:
        w.write(samples)
        return w.finish(tags, chapters)
    except BaseException:
        w.abort()
        raise


def write_tags(path: Path, tags: Tags, chapters: list[ChapterMark] | None = None) -> None:
    from mutagen.id3 import APIC, CHAP, COMM, CTOC, ID3, TALB, TCON, TIT2, TPE1, TRCK, CTOCFlags, Encoding

    id3 = ID3()
    enc = Encoding.UTF16  # Burmese titles survive in every player
    id3.add(TIT2(encoding=enc, text=tags.title))
    if tags.album:
        id3.add(TALB(encoding=enc, text=tags.album))
    if tags.artist:
        id3.add(TPE1(encoding=enc, text=tags.artist))
    if tags.track:
        id3.add(TRCK(encoding=enc, text=f"{tags.track}/{tags.track_count}" if tags.track_count else str(tags.track)))
    id3.add(TCON(encoding=enc, text=tags.genre))
    if tags.comment:
        id3.add(COMM(encoding=enc, lang="eng", desc="", text=tags.comment))
    if tags.cover:
        data, mime = tags.cover
        id3.add(APIC(encoding=Encoding.LATIN1, mime=mime, type=3, desc="Cover", data=data))
    if chapters:
        ids = [f"chp{i}" for i in range(len(chapters))]
        id3.add(CTOC(element_id="toc", flags=CTOCFlags.TOP_LEVEL | CTOCFlags.ORDERED, child_element_ids=ids,
                     sub_frames=[TIT2(encoding=enc, text=tags.album or tags.title)]))
        for cid, ch in zip(ids, chapters):
            id3.add(CHAP(element_id=cid, start_time=ch.start_ms, end_time=ch.end_ms,
                         start_offset=0xFFFFFFFF, end_offset=0xFFFFFFFF,
                         sub_frames=[TIT2(encoding=enc, text=ch.title)]))
    id3.save(str(path), v2_version=3)


def safe_file_name(name: str, limit: int = 80) -> str:
    name = re.sub(r'[/\\:*?"<>|\n\r\t]+', " ", name)
    name = re.sub(r"\s+", " ", name).strip().strip(".")
    return name[:limit] or "Untitled"


def chapter_file_name(chapter: int, total: int, title: str) -> str:
    """"03 - Chapter Title.mp3" (zero-padded to the chapter count's width, min 2)."""
    width = max(2, len(str(total)))
    return f"{chapter + 1:0{width}d} - {safe_file_name(title)}.mp3"
