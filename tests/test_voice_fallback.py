"""Which voice is selected when the current one disappears."""

import types

import pytest

pytest.importorskip("PySide6")

from sarphat.settings import Settings  # noqa: E402
from sarphat.ui.controllers import AppController  # noqa: E402


def _fallback(settings, **kw):
    fake = types.SimpleNamespace(settings=settings)
    return AppController._fallback_voice(fake, "howard-0.6b", **kw)


def test_goes_back_to_the_previous_voice():
    s = Settings()
    s.voices["howard-0.6b"] = "user:mine"
    s.previous_voices["howard-0.6b"] = "male"
    assert _fallback(s, exclude="user:mine") == "male"


def test_first_preset_when_no_previous():
    s = Settings()
    s.voices["howard-0.6b"] = "user:mine"
    assert _fallback(s, exclude="user:mine") == "female"


def test_previous_voice_that_is_gone_is_skipped():
    s = Settings()
    s.previous_voices["howard-0.6b"] = "user:deleted"
    assert _fallback(s, available={"female", "male"}) == "female"
