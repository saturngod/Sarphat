"""Engine interface shared by every model/backend, and `create_engine`."""

from __future__ import annotations

import os
import threading
from dataclasses import dataclass
from pathlib import Path
from typing import Callable, Literal, Protocol, runtime_checkable

import numpy as np

from .. import paths
from . import catalog, download
from .catalog import ModelSpec


class EngineError(Exception):
    pass


class Cancelled(Exception):
    pass


@dataclass(frozen=True)
class Voice:
    id: str
    name: str
    kind: Literal["preset", "reference"]
    ref_audio: Path | None = None  # clone models
    ref_text: str | None = None  # optional transcript (Howard ICL cloning; not used in v1)


@runtime_checkable
class TTSEngine(Protocol):
    spec: ModelSpec
    backend: str
    sample_rate: int

    def load(self, progress: Callable[[str], None]) -> None: ...
    def voices(self) -> list[Voice]: ...
    def synthesize(self, text: str, voice: Voice, cancel: threading.Event) -> np.ndarray: ...
    def close(self) -> None: ...


def user_voices(model_id: str) -> list[Voice]:
    """User-added reference clips for clone models: <data>/voices/<model>/<id>.wav (+ .txt name)."""
    folder = paths.voices_dir() / model_id
    if not folder.exists():
        return []
    out = []
    for wav in sorted(folder.glob("*.wav")):
        name_file = wav.with_suffix(".name")
        name = name_file.read_text(encoding="utf-8").strip() if name_file.exists() else wav.stem
        out.append(Voice(id=f"user:{wav.stem}", name=name, kind="reference", ref_audio=wav))
    return out


def best_backend(spec: ModelSpec) -> str | None:
    """mlx > gguf for Howard on Apple silicon; gguf elsewhere; onnx for Nara.
    Installed backends are preferred; SARPHAT_BACKEND overrides."""
    forced = os.environ.get("SARPHAT_BACKEND")
    if forced and forced in spec.backends:
        return forced
    order = ["mlx", "gguf", "onnx"]
    candidates = [b for b in order if b in spec.backends and catalog.backend_available(b)[0]]
    installed = [b for b in candidates if download.is_installed(spec, b)]
    if installed:
        return installed[0]
    return candidates[0] if candidates else None


def create_engine(model_id: str, backend: str | None = None, **options) -> TTSEngine:
    spec = catalog.get(model_id)
    backend = backend or best_backend(spec)
    if backend is None:
        raise EngineError(f"No backend for {spec.display_name} can run on this machine.")
    ok, why = catalog.backend_available(backend)
    if not ok:
        raise EngineError(why)
    if spec.id == "nara-mini-v1" and backend == "onnx":
        from .nara_onnx import NaraEngine

        return NaraEngine(spec, **options)
    if spec.id == "howard-0.6b" and backend == "mlx":
        from .howard_mlx import HowardMLXEngine

        return HowardMLXEngine(spec, **options)
    if spec.id == "howard-0.6b" and backend == "gguf":
        from .howard_gguf import HowardGGUFEngine

        return HowardGGUFEngine(spec, **options)
    raise EngineError(f"{spec.display_name} has no {backend} backend.")


def check_cancel(cancel: threading.Event | None) -> None:
    if cancel is not None and cancel.is_set():
        raise Cancelled()
