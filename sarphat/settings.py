"""User settings (JSON in app data): active model/voice, reading and export options."""

from __future__ import annotations

import threading
from dataclasses import asdict, dataclass, field, fields

from . import paths


@dataclass
class Settings:
    model_id: str = "nara-mini-v1"
    backend: str = ""  # "" = best available
    #: model id → voice id
    voices: dict[str, str] = field(default_factory=lambda: {"nara-mini-v1": "shoon", "howard-0.6b": "female"})
    # The voice chosen before the current one, per model: where to go back to
    # when the current voice (e.g. a recorded one) is removed.
    previous_voices: dict[str, str] = field(default_factory=dict)
    speed: float = 1.0
    microphone: str = ""  # input device name for recording; "" = system default
    paragraph_pause: str = "normal"  # short | normal | long
    howard_quant: str = "Q8_0"  # Q8_0 | Q4_K_M (GGUF only)
    follow_along: bool = True
    sleep_minutes: int = 0
    # Appearance
    ui_language: str = ""  # "" = follow OS, else "my" | "en"
    theme: str = "auto"  # auto | light | paper | dusk | night | black
    font: str = "Noto Sans Myanmar"
    font_size: int = 20
    line_height: float = 2.0
    paragraph_spacing: float = 0.8
    margins: str = "normal"  # narrow | normal | wide
    justify: bool = False
    layout: str = "scroll"  # scroll | one | two
    dim_rest: bool = False
    # Export
    bitrate: int = 64
    export_output: str = "per_chapter"  # per_chapter | single | both
    export_while_playing: str = "pause"  # pause | slow
    export_folder: str = ""
    background_listening: bool = False
    onboarded: bool = False
    #: "model/backend" → measured real-time factor on this machine
    measured_rtf: dict[str, float] = field(default_factory=dict)
    window: list[int] = field(default_factory=list)  # x, y, w, h

    def voice_for(self, model_id: str) -> str:
        return self.voices.get(model_id, "")

    @property
    def paragraph_pause_seconds(self) -> float:
        return {"short": 0.3, "normal": 0.5, "long": 0.9}.get(self.paragraph_pause, 0.5)


_lock = threading.Lock()


def _path():
    return paths.data_dir() / "settings.json"


def load() -> Settings:
    raw = paths.read_json(_path(), {})
    known = {f.name for f in fields(Settings)}
    try:
        s = Settings(**{k: v for k, v in raw.items() if k in known})
    except TypeError:
        return Settings()
    # Howard's old "Narrator" preset was the Male clip under another name.
    if s.voices.get("howard-0.6b") == "reference":
        s.voices["howard-0.6b"] = "male"
    return s


def save(s: Settings) -> None:
    with _lock:
        paths.atomic_write_json(_path(), asdict(s))
