import threading
import time

import numpy as np

from sarphat.tts import catalog
from sarphat.tts.base import Cancelled, Voice


class FakeEngine:
    """Deterministic engine: 0.05 s of audio per character, optional delay."""

    backend = "fake"

    def __init__(self, model_id="nara-mini-v1", delay=0.0, fail_on=None):
        self.spec = catalog.get(model_id)
        self.sample_rate = 24000
        self.delay = delay
        self.fail_on = fail_on
        self.calls = []
        self.loaded = False

    def load(self, progress):
        progress("fake ready")
        self.loaded = True

    def voices(self):
        return [Voice("v1", "Voice 1", "preset")]

    def synthesize(self, text, voice, cancel):
        self.calls.append(text)
        if self.delay:
            end = time.monotonic() + self.delay
            while time.monotonic() < end:
                if cancel is not None and cancel.is_set():
                    raise Cancelled()
                time.sleep(0.002)
        if self.fail_on and self.fail_on in text:
            raise RuntimeError("boom")
        n = int(len(text) * 0.05 * self.sample_rate)
        return (0.1 * np.sin(np.arange(n) / 10)).astype(np.float32)

    def close(self):
        self.loaded = False


VOICE = Voice("v1", "Voice 1", "preset")
