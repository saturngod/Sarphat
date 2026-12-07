"""reader.js must wrap exactly the text the Python splitter speaks, or highlights drift."""

import importlib.util
import json
import os
import subprocess
import sys
from pathlib import Path

import pytest

from .conftest import build_epub

pytestmark = pytest.mark.skipif(
    importlib.util.find_spec("PySide6") is None
    or importlib.util.find_spec("PySide6.QtWebEngineWidgets") is None,
    reason="PySide6 with WebEngine not installed",
)


def _norm(s: str) -> str:
    return " ".join(s.split())


@pytest.mark.parametrize("version", [2, 3])
def test_segments_wrap_the_spoken_text(tmp_path, version):
    epub = build_epub(tmp_path / f"book{version}.epub", version=version)
    env = dict(os.environ, QT_QPA_PLATFORM="offscreen", SARPHAT_HOME=str(tmp_path / "home"))
    env.setdefault("QTWEBENGINE_CHROMIUM_FLAGS", "--no-sandbox --disable-gpu")
    probe = Path(__file__).with_name("dom_alignment_probe.py")
    proc = subprocess.run(
        [sys.executable, str(probe), str(epub)],
        capture_output=True, text=True, encoding="utf-8", env=env, timeout=120,
    )
    line = next((ln for ln in proc.stdout.splitlines() if ln.startswith("RESULT ")), None)
    assert line, f"probe produced no result\nstdout:\n{proc.stdout}\nstderr:\n{proc.stderr[-3000:]}"
    assert line != "RESULT timeout", proc.stderr[-3000:]
    chapters = json.loads(line[len("RESULT "):])
    assert chapters
    for ch in chapters:
        assert ch["ok"]
        for n, text in enumerate(ch["expected"]):
            assert _norm(ch["wrapped"].get(str(n), "")) == _norm(text), (n, text, ch["wrapped"])
