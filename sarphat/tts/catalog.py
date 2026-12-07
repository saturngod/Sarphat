"""Static model catalog: one ModelSpec per model, with per-backend file lists."""

from __future__ import annotations

import importlib.util
import platform
import sys
from dataclasses import dataclass, field
from typing import Literal

HOWARD_REPO = "aungzaythant/Howard-0.6B"
HOWARD_REVISION = "9d968fe15f3f05a41ca7ad7ad0190b109eda2432"
NARA_REPO = "YeeNyunn/nara-mini-v1"
NARA_REVISION = "3bb67349a64aa700c48964687f02c69635d4eeb9"

#: qwentts.cpp commit Howard's GGUFs were converted with.
QWENTTS_COMMIT = "2edb35f87b709a070b2d5379f77e5c52a1daa585"


@dataclass(frozen=True)
class RemoteFile:
    path: str  # path inside the repo
    size: int
    sha256: str = ""
    repo: str = ""  # override (e.g. a Space for preset voices)
    repo_type: str = "model"
    revision: str = ""


@dataclass(frozen=True)
class BackendFiles:
    """Files one backend needs. `groups` are optional, user-selectable parts
    (Nara voices, Howard GGUF quantizations); `common` is always fetched."""

    repo: str
    revision: str
    common: tuple[RemoteFile, ...] = ()
    groups: dict[str, tuple[RemoteFile, ...]] = field(default_factory=dict)
    #: which groups are mutually exclusive alternatives (pick one) vs. any subset
    group_mode: Literal["any", "one"] = "any"

    def files(self, groups: list[str] | tuple[str, ...] | None = None) -> list[RemoteFile]:
        chosen = list(self.groups) if groups is None else [g for g in groups if g in self.groups]
        out = list(self.common)
        for g in chosen:
            out.extend(self.groups[g])
        return out

    def size(self, groups=None) -> int:
        return sum(f.size for f in self.files(groups))


@dataclass(frozen=True)
class PresetVoice:
    id: str
    name: str
    file: str = ""  # reference clip path (clone models), relative to the backend folder


@dataclass(frozen=True)
class ModelSpec:
    id: str
    display_name: str
    repo: str
    backends: dict[str, BackendFiles]
    sample_rate: int
    voice_kind: Literal["preset", "clone"]
    max_segment_chars: int
    target_segment_chars: int
    license: str
    attribution: str
    description: str
    languages: str
    speed_class: str
    presets: tuple[PresetVoice, ...] = ()
    merge_below: int = 0


_HOWARD_MLX_FILES = (
    RemoteFile("mlx/config.json", 5522),
    RemoteFile("mlx/generation_config.json", 245),
    RemoteFile("mlx/merges.txt", 1671839),
    RemoteFile("mlx/model.safetensors", 1304461214),
    RemoteFile("mlx/model.safetensors.index.json", 77731),
    RemoteFile("mlx/preprocessor_config.json", 127),
    RemoteFile("mlx/tokenizer_config.json", 7344),
    RemoteFile("mlx/vocab.json", 2776833),
    RemoteFile("mlx/speech_tokenizer/config.json", 2336),
    RemoteFile("mlx/speech_tokenizer/configuration.json", 76),
    RemoteFile("mlx/speech_tokenizer/model.safetensors", 682293092),
    RemoteFile("mlx/speech_tokenizer/preprocessor_config.json", 234),
)

_SPACE = "aungzaythant/Howard-0.6B"
_HOWARD_VOICES = (
    RemoteFile("static/assets/voice-female.wav", 215118, repo=_SPACE, repo_type="space", revision="main"),
    RemoteFile("static/assets/voice-male.wav", 212204, repo=_SPACE, repo_type="space", revision="main"),
)
# The model repo's assets/voice-reference.wav (once listed as "Narrator") is the
# same file as voice-male.wav, so it is not offered as a separate voice.

HOWARD = ModelSpec(
    id="howard-0.6b",
    display_name="Howard 0.6B",
    repo=HOWARD_REPO,
    backends={
        "mlx": BackendFiles(HOWARD_REPO, HOWARD_REVISION, common=_HOWARD_MLX_FILES + _HOWARD_VOICES),
        "gguf": BackendFiles(
            HOWARD_REPO,
            HOWARD_REVISION,
            common=(
                RemoteFile("gguf/Howard-12Hz-codec-Q8_0.gguf", 291150624,
                           "1883beeed99348fc35e23dd225e9082f93f6f8c109330a33d935baa8acdbfd94"),
            ) + _HOWARD_VOICES,
            groups={
                "Q8_0": (RemoteFile("gguf/Howard-0.6B-Q8_0.gguf", 992615488,
                                    "6405f6d2a525a97242cd87f90bd57eecb7b866222f3b659041b71270f1f211e9"),),
                "Q4_K_M": (RemoteFile("gguf/Howard-0.6B-Q4_K_M.gguf", 628905024,
                                      "4b5a1e6ecf107392e6bf66aceb608f181a588c5a7f6685b74557d85beeb94c01"),),
            },
            group_mode="one",
        ),
    },
    sample_rate=24000,
    voice_kind="clone",
    max_segment_chars=140,
    target_segment_chars=50,
    license="Apache-2.0",
    attribution="Howard 0.6B by aungzaythant — Qwen3-TTS fine-tune for Burmese. "
    "https://huggingface.co/aungzaythant/Howard-0.6B — Apache 2.0.",
    description="Natural voice · Burmese + English · voice cloning",
    languages="Burmese, English",
    speed_class="GPU recommended",
    presets=(
        PresetVoice("female", "Female", "static/assets/voice-female.wav"),
        PresetVoice("male", "Male", "static/assets/voice-male.wav"),
    ),
)

NARA_VOICES = ("shoon", "thazin", "ko-banyar", "htet-myat")
_NARA_SUMS = {
    "htet-myat": ("408df3eb84f516d27a2a09d416572ca58712412148c5fd2fd403df225c727f48",
                  "c9ddd2726904c91a56f3dc9bb43bbf3e75a6f472a820e4e61db4e25af617b5bd",
                  "4f9d724b894d9ad17f055361b465addf4a2b6f20c0b63ae9592a6665015c5c2f", 46300),
    "ko-banyar": ("021077f87009fd406c0b83645c94401f03c4f69cd767a5fb8197d3ba659d250c",
                  "272ea5129a268995d17e7c551380fa021300d275f6d1d8c4c4b267bf389f6c77",
                  "4d08270607b233aef90d819ef37ed34411c28ac68ae5015343b81e506cb6a694", 46161),
    "shoon": ("317c6248bbee3091152333e0d9976c3005bbf30e131552d4fb2585e879291814",
              "96d01ea2e861cfc38b0423b56f56896404a786382b2af1f4a8299464df6b06ae",
              "e98214f5c1f9710bb4e0ae3e40e6baa3ef3a8667400c0f2bdae8980020717d1a", 40669),
    "thazin": ("2fea887904a2e7098757e4a1a111b6c59ceae8f1ce76f78f8600cb0e66e58824",
               "61f4e9c34624540d8e9ab8163f741b785bc2f17f7db8a98694aa87720d1fa7cd",
               "56aabb3af53b530e522155ea78edca6547f3eed35da47ff39522d18c4b3a83be", 46149),
}


def _nara_voice_files(v: str) -> tuple[RemoteFile, ...]:
    dec, enc, js, js_size = _NARA_SUMS[v]
    return (
        RemoteFile(f"onnx/{v}/encoder.onnx", 78268090, enc),
        RemoteFile(f"onnx/{v}/decoder.onnx", 111686677, dec),
        RemoteFile(f"onnx/{v}/voice.json", js_size, js),
    )


NARA = ModelSpec(
    id="nara-mini-v1",
    display_name="Nara Mini v1",
    repo=NARA_REPO,
    backends={
        "onnx": BackendFiles(
            NARA_REPO,
            NARA_REVISION,
            common=(
                RemoteFile("LICENSE", 11358, "cfc7749b96f63bd31c3c42b5c471bf756814053e847c10f3eb003417bc523d30"),
                RemoteFile("NOTICE", 604, "0397f0ae81659cb93cb95ec1183dfb0f2be56663adba3f42b5aa1820f58814f3"),
            ),
            groups={v: _nara_voice_files(v) for v in NARA_VOICES},
            group_mode="any",
        )
    },
    sample_rate=24000,
    voice_kind="preset",
    max_segment_chars=140,  # Nara's own cap is ~200 chars / 508 phonemes
    target_segment_chars=50,
    license="Apache-2.0",
    attribution="Uses Nara Mini v1 by Nara contributors, a Kokoro-based Burmese and English speech model. "
    "https://naraaudio.app — https://huggingface.co/YeeNyunn/nara-mini-v1. "
    "Licensed under Apache 2.0; see the accompanying LICENSE and NOTICE.",
    description="Fast on any CPU · Burmese only",
    languages="Burmese",
    speed_class="Fast on CPU",
    presets=(
        PresetVoice("shoon", "Shoon"),
        PresetVoice("thazin", "Thazin"),
        PresetVoice("ko-banyar", "Ko Banyar"),
        PresetVoice("htet-myat", "Htet Myat"),
    ),
    merge_below=10,
)

MODELS: dict[str, ModelSpec] = {m.id: m for m in (NARA, HOWARD)}


def get(model_id: str) -> ModelSpec:
    try:
        return MODELS[model_id]
    except KeyError:
        raise KeyError(f"Unknown model {model_id!r}; choose one of {', '.join(MODELS)}") from None


def is_apple_silicon() -> bool:
    return sys.platform == "darwin" and platform.machine() == "arm64"


def backend_available(backend: str) -> tuple[bool, str]:
    """Whether a backend can run on this machine, and why not."""
    if backend == "onnx":
        ok = importlib.util.find_spec("onnxruntime") is not None
        return ok, "" if ok else "Install the onnx extra (onnxruntime)."
    if backend == "mlx":
        if not is_apple_silicon():
            return False, "MLX needs a Mac with Apple silicon."
        ok = importlib.util.find_spec("mlx_audio") is not None
        return ok, "" if ok else "Install the mlx extra (mlx, mlx-audio)."
    if backend == "gguf":
        from .howard_gguf import find_binary, find_server

        ok = find_binary() is not None or find_server() is not None
        return ok, "" if ok else "The qwen-tts runtime is not installed (scripts/build_qwentts.py)."
    return False, f"Unknown backend {backend}"


def recommended_model() -> str:
    """Apple silicon → Howard, otherwise Nara (first-run recommendation)."""
    return HOWARD.id if is_apple_silicon() and backend_available("mlx")[0] else NARA.id
