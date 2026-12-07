"""User voice clips: formats libsndfile can't read go through a system decoder."""

from pathlib import Path

import numpy as np
import pytest
import soundfile as sf

from sarphat.audio import voice_clip


def _tone(seconds: float, sr: int = 44100) -> np.ndarray:
    t = np.arange(int(seconds * sr)) / sr
    return (0.3 * np.sin(2 * np.pi * 220 * t)).astype(np.float32)


def test_wav_loads_directly(tmp_path: Path):
    wav = tmp_path / "clip.wav"
    sf.write(wav, _tone(6), 44100)
    x = voice_clip.load_file(wav)
    assert abs(len(x) / voice_clip.TARGET_SR - 6) < 0.2


def test_unreadable_format_uses_converter(tmp_path: Path, monkeypatch):
    clip = tmp_path / "clip.m4a"
    clip.write_bytes(b"not audio libsndfile knows")

    def convert(src, dst):
        sf.write(dst, _tone(7), 44100)
        return True

    monkeypatch.setattr(voice_clip, "_convert_to_wav", convert)
    x = voice_clip.load_file(clip)
    assert abs(len(x) / voice_clip.TARGET_SR - 7) < 0.2


def test_unreadable_format_without_converter_explains(tmp_path: Path, monkeypatch):
    clip = tmp_path / "clip.m4a"
    clip.write_bytes(b"not audio libsndfile knows")
    monkeypatch.setattr(voice_clip, "_convert_to_wav", lambda src, dst: False)
    with pytest.raises(ValueError, match="WAV, MP3, FLAC or OGG"):
        voice_clip.load_file(clip)


class _FakeStream:
    """Stands in for sounddevice.InputStream: feeds a 220 Hz tone at 48 kHz."""

    def __init__(self, samplerate, channels, dtype, callback, device=None):
        self.sr, self.cb = samplerate, callback

    def start(self):
        t = np.arange(self.sr * 6) / self.sr
        tone = (0.3 * np.sin(2 * np.pi * 220 * t)).astype(np.float32).reshape(-1, 1)
        for i in range(0, len(tone), 4800):
            block = tone[i:i + 4800]
            self.cb(block, len(block), None, None)

    def stop(self):
        pass

    def close(self):
        pass


def test_recorder_uses_device_rate_and_resamples(monkeypatch):
    import sys
    import types

    fake = types.SimpleNamespace(
        query_devices=lambda kind=None: {"default_samplerate": 48000.0},
        InputStream=_FakeStream,
    )
    monkeypatch.setitem(sys.modules, "sounddevice", fake)
    rec = voice_clip.Recorder()
    rec.start()
    assert rec.sample_rate == 48000 and abs(rec.seconds - 6) < 0.01 and rec.level > 0.2
    clip = rec.finish()
    assert abs(len(clip) / voice_clip.TARGET_SR - 6) < 0.2


def test_transcript_saved_and_removed_with_voice():
    clip = np.zeros(voice_clip.TARGET_SR * 6, np.float32) + 0.1
    wav = voice_clip.save_user_voice("howard-0.6b", "Test", clip, "စာ")
    assert wav.with_suffix(".txt").read_text(encoding="utf-8") == "စာ"
    voice_clip.remove_user_voice("howard-0.6b", "user:" + wav.stem)
    assert not wav.exists() and not wav.with_suffix(".txt").exists()


def _fake_sd(devices, default_index):
    import types

    def query_devices(device=None, kind=None):
        if kind == "input":
            return devices[default_index]
        if device is not None:
            return devices[device]
        return devices

    return types.SimpleNamespace(query_devices=query_devices, InputStream=_FakeStream)


def test_input_devices_lists_microphones_once(monkeypatch):
    import sys

    devs = [
        {"name": "Speakers", "max_input_channels": 0, "hostapi": 0, "default_samplerate": 48000.0},
        {"name": "MacBook Pro Microphone", "max_input_channels": 1, "hostapi": 0, "default_samplerate": 48000.0},
        {"name": "krisp microphone", "max_input_channels": 1, "hostapi": 0, "default_samplerate": 16000.0},
        {"name": "MacBook Pro Microphone", "max_input_channels": 1, "hostapi": 1, "default_samplerate": 48000.0},
    ]
    monkeypatch.setitem(sys.modules, "sounddevice", _fake_sd(devs, 1))
    names, default = voice_clip.input_devices()
    assert names == ["MacBook Pro Microphone", "krisp microphone"] and default == "MacBook Pro Microphone"


def test_recorder_opens_the_chosen_microphone(monkeypatch):
    import sys

    devs = [
        {"name": "MacBook Pro Microphone", "max_input_channels": 1, "hostapi": 0, "default_samplerate": 48000.0},
        {"name": "krisp microphone", "max_input_channels": 1, "hostapi": 0, "default_samplerate": 16000.0},
    ]
    opened = {}

    class Stream(_FakeStream):
        def __init__(self, device=None, **kw):
            opened["device"] = device
            super().__init__(**kw)

    sd = _fake_sd(devs, 0)
    sd.InputStream = Stream
    monkeypatch.setitem(sys.modules, "sounddevice", sd)
    rec = voice_clip.Recorder(device="krisp microphone")
    rec.start()
    assert opened["device"] == 1 and rec.sample_rate == 16000
    rec.stop()

    gone = voice_clip.Recorder(device="Unplugged USB mic")
    gone.start()
    assert opened["device"] is None and gone.sample_rate == 48000
