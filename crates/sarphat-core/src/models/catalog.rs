//! Static model catalog: one [`ModelSpec`] per model, with per-backend file
//! lists, sizes and SHA-256 sums. Same data as `sarphat/tts/catalog.py`.

use crate::text::SegmentParams;

pub const HOWARD_REPO: &str = "aungzaythant/Howard-0.6B";
pub const HOWARD_REVISION: &str = "9d968fe15f3f05a41ca7ad7ad0190b109eda2432";
pub const NARA_REPO: &str = "YeeNyunn/nara-mini-v1";
pub const NARA_REVISION: &str = "3bb67349a64aa700c48964687f02c69635d4eeb9";
pub const NEUTTS_REPO: &str = "neuphonic/neutts-mini-1";
/// Hugging Face asks for an account for NeuTTS's files, so the app gets unchanged copies
/// from Sagarwar's server (the same ones its iOS app uses), checked by SHA-256.
pub const NEUTTS_BASE_URL: &str = "https://sagarwar-files.myanmars.app/models/neutts-mini-1";
/// qwentts.cpp commit Howard's GGUFs were converted with.
pub const QWENTTS_COMMIT: &str = "2edb35f87b709a070b2d5379f77e5c52a1daa585";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RemoteFile {
    /// Path inside the repo; also the path under the backend folder on disk.
    pub path: &'static str,
    pub size: u64,
    pub sha256: &'static str,
    /// Overrides (e.g. a Space for preset voices); empty = the backend's.
    pub repo: &'static str,
    pub repo_type: RepoType,
    pub revision: &'static str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RepoType {
    Model,
    Space,
    /// Not on Hugging Face: `repo` is the folder's URL, and there is no revision.
    Url,
}

const fn file(path: &'static str, size: u64, sha256: &'static str) -> RemoteFile {
    RemoteFile { path, size, sha256, repo: "", repo_type: RepoType::Model, revision: "" }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GroupMode {
    /// Any subset of the groups (Nara voices).
    Any,
    /// Mutually exclusive alternatives, pick one (Howard GGUF quantizations).
    One,
}

/// Files one backend needs. `groups` are optional, user-selectable parts;
/// `common` is always fetched.
#[derive(Debug, Clone, Copy)]
pub struct BackendFiles {
    pub repo: &'static str,
    pub revision: &'static str,
    pub common: &'static [RemoteFile],
    pub groups: &'static [(&'static str, &'static [RemoteFile])],
    pub group_mode: GroupMode,
}

impl BackendFiles {
    pub fn group(&self, name: &str) -> Option<&'static [RemoteFile]> {
        self.groups.iter().find(|(g, _)| *g == name).map(|(_, f)| *f)
    }

    pub fn group_names(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.groups.iter().map(|(g, _)| *g)
    }

    /// Common files plus the chosen groups (all groups for `None`; unknown names ignored).
    pub fn files(&self, groups: Option<&[&str]>) -> Vec<RemoteFile> {
        let mut out = self.common.to_vec();
        match groups {
            None => self.groups.iter().for_each(|(_, f)| out.extend_from_slice(f)),
            Some(gs) => gs.iter().filter_map(|g| self.group(g)).for_each(|f| out.extend_from_slice(f)),
        }
        out
    }

    pub fn size(&self, groups: Option<&[&str]>) -> u64 {
        self.files(groups).iter().map(|f| f.size).sum()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PresetVoice {
    pub id: &'static str,
    pub name: &'static str,
    /// Reference clip (clone models), relative to the backend folder.
    pub file: &'static str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VoiceKind {
    Preset,
    Clone,
}

#[derive(Debug, Clone, Copy)]
pub struct ModelSpec {
    pub id: &'static str,
    pub display_name: &'static str,
    pub repo: &'static str,
    /// Backend name ("onnx", "gguf", "mlx", "neutts") → files. Names are folder names on disk.
    pub backends: &'static [(&'static str, BackendFiles)],
    pub sample_rate: u32,
    pub voice_kind: VoiceKind,
    pub max_segment_chars: usize,
    pub target_segment_chars: usize,
    pub merge_below: usize,
    pub license: &'static str,
    pub attribution: &'static str,
    pub description: &'static str,
    pub languages: &'static str,
    pub speed_class: &'static str,
    pub presets: &'static [PresetVoice],
}

impl ModelSpec {
    pub fn backend(&self, name: &str) -> Option<&'static BackendFiles> {
        self.backends.iter().find(|(b, _)| *b == name).map(|(_, f)| f)
    }

    pub fn backend_names(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.backends.iter().map(|(b, _)| *b)
    }

    pub fn segment_params(&self) -> SegmentParams {
        SegmentParams {
            max_characters: self.max_segment_chars,
            target_characters: self.target_segment_chars,
            merge_below: self.merge_below,
        }
    }
}

const HOWARD_MLX_FILES: &[RemoteFile] = &[
    file("mlx/config.json", 5522, ""),
    file("mlx/generation_config.json", 245, ""),
    file("mlx/merges.txt", 1671839, ""),
    file("mlx/model.safetensors", 1304461214, ""),
    file("mlx/model.safetensors.index.json", 77731, ""),
    file("mlx/preprocessor_config.json", 127, ""),
    file("mlx/tokenizer_config.json", 7344, ""),
    file("mlx/vocab.json", 2776833, ""),
    file("mlx/speech_tokenizer/config.json", 2336, ""),
    file("mlx/speech_tokenizer/configuration.json", 76, ""),
    file("mlx/speech_tokenizer/model.safetensors", 682293092, ""),
    file("mlx/speech_tokenizer/preprocessor_config.json", 234, ""),
];

const fn space_voice(path: &'static str, size: u64) -> RemoteFile {
    RemoteFile {
        path,
        size,
        sha256: "",
        repo: "aungzaythant/Howard-0.6B",
        repo_type: RepoType::Space,
        revision: "main",
    }
}

const HOWARD_VOICE_FEMALE: RemoteFile = space_voice("static/assets/voice-female.wav", 215118);
const HOWARD_VOICE_MALE: RemoteFile = space_voice("static/assets/voice-male.wav", 212204);
// The model repo's assets/voice-reference.wav is the same file as voice-male.wav,
// so it is not offered as a separate voice.

const HOWARD_MLX_COMMON: &[RemoteFile] = &{
    let mut out = [HOWARD_VOICE_FEMALE; 14];
    let mut i = 0;
    while i < HOWARD_MLX_FILES.len() {
        out[i] = HOWARD_MLX_FILES[i];
        i += 1;
    }
    out[12] = HOWARD_VOICE_FEMALE;
    out[13] = HOWARD_VOICE_MALE;
    out
};

pub const HOWARD: ModelSpec = ModelSpec {
    id: "howard-0.6b",
    display_name: "Howard 0.6B",
    repo: HOWARD_REPO,
    backends: &[
        (
            "mlx",
            BackendFiles {
                repo: HOWARD_REPO,
                revision: HOWARD_REVISION,
                common: HOWARD_MLX_COMMON,
                groups: &[],
                group_mode: GroupMode::Any,
            },
        ),
        (
            "gguf",
            BackendFiles {
                repo: HOWARD_REPO,
                revision: HOWARD_REVISION,
                common: &[
                    file(
                        "gguf/Howard-12Hz-codec-Q8_0.gguf",
                        291150624,
                        "1883beeed99348fc35e23dd225e9082f93f6f8c109330a33d935baa8acdbfd94",
                    ),
                    HOWARD_VOICE_FEMALE,
                    HOWARD_VOICE_MALE,
                ],
                groups: &[
                    (
                        "Q8_0",
                        &[file(
                            "gguf/Howard-0.6B-Q8_0.gguf",
                            992615488,
                            "6405f6d2a525a97242cd87f90bd57eecb7b866222f3b659041b71270f1f211e9",
                        )],
                    ),
                    (
                        "Q4_K_M",
                        &[file(
                            "gguf/Howard-0.6B-Q4_K_M.gguf",
                            628905024,
                            "4b5a1e6ecf107392e6bf66aceb608f181a588c5a7f6685b74557d85beeb94c01",
                        )],
                    ),
                ],
                group_mode: GroupMode::One,
            },
        ),
    ],
    sample_rate: 24000,
    voice_kind: VoiceKind::Clone,
    max_segment_chars: 140,
    target_segment_chars: 50,
    merge_below: 0,
    license: "Apache-2.0",
    attribution: "Howard 0.6B by aungzaythant — Qwen3-TTS fine-tune for Burmese. \
                  https://huggingface.co/aungzaythant/Howard-0.6B — Apache 2.0.",
    description: "Natural voice · Burmese + English · voice cloning",
    languages: "Burmese, English",
    speed_class: "GPU recommended",
    presets: &[
        PresetVoice { id: "female", name: "Female", file: "static/assets/voice-female.wav" },
        PresetVoice { id: "male", name: "Male", file: "static/assets/voice-male.wav" },
    ],
};

pub const NARA_VOICES: [&str; 4] = ["shoon", "thazin", "ko-banyar", "htet-myat"];

macro_rules! nara_voice {
    ($v:literal, $dec:literal, $enc:literal, $js:literal, $js_size:literal) => {
        &[
            file(concat!("onnx/", $v, "/encoder.onnx"), 78268090, $enc),
            file(concat!("onnx/", $v, "/decoder.onnx"), 111686677, $dec),
            file(concat!("onnx/", $v, "/voice.json"), $js_size, $js),
        ]
    };
}

pub const NARA: ModelSpec = ModelSpec {
    id: "nara-mini-v1",
    display_name: "Nara Mini v1",
    repo: NARA_REPO,
    backends: &[(
        "onnx",
        BackendFiles {
            repo: NARA_REPO,
            revision: NARA_REVISION,
            common: &[
                file("LICENSE", 11358, "cfc7749b96f63bd31c3c42b5c471bf756814053e847c10f3eb003417bc523d30"),
                file("NOTICE", 604, "0397f0ae81659cb93cb95ec1183dfb0f2be56663adba3f42b5aa1820f58814f3"),
            ],
            groups: &[
                (
                    "shoon",
                    nara_voice!(
                        "shoon",
                        "317c6248bbee3091152333e0d9976c3005bbf30e131552d4fb2585e879291814",
                        "96d01ea2e861cfc38b0423b56f56896404a786382b2af1f4a8299464df6b06ae",
                        "e98214f5c1f9710bb4e0ae3e40e6baa3ef3a8667400c0f2bdae8980020717d1a",
                        40669
                    ),
                ),
                (
                    "thazin",
                    nara_voice!(
                        "thazin",
                        "2fea887904a2e7098757e4a1a111b6c59ceae8f1ce76f78f8600cb0e66e58824",
                        "61f4e9c34624540d8e9ab8163f741b785bc2f17f7db8a98694aa87720d1fa7cd",
                        "56aabb3af53b530e522155ea78edca6547f3eed35da47ff39522d18c4b3a83be",
                        46149
                    ),
                ),
                (
                    "ko-banyar",
                    nara_voice!(
                        "ko-banyar",
                        "021077f87009fd406c0b83645c94401f03c4f69cd767a5fb8197d3ba659d250c",
                        "272ea5129a268995d17e7c551380fa021300d275f6d1d8c4c4b267bf389f6c77",
                        "4d08270607b233aef90d819ef37ed34411c28ac68ae5015343b81e506cb6a694",
                        46161
                    ),
                ),
                (
                    "htet-myat",
                    nara_voice!(
                        "htet-myat",
                        "408df3eb84f516d27a2a09d416572ca58712412148c5fd2fd403df225c727f48",
                        "c9ddd2726904c91a56f3dc9bb43bbf3e75a6f472a820e4e61db4e25af617b5bd",
                        "4f9d724b894d9ad17f055361b465addf4a2b6f20c0b63ae9592a6665015c5c2f",
                        46300
                    ),
                ),
            ],
            group_mode: GroupMode::Any,
        },
    )],
    sample_rate: 24000,
    voice_kind: VoiceKind::Preset,
    max_segment_chars: 140, // Nara's own cap is ~200 chars / 508 phonemes
    target_segment_chars: 50,
    merge_below: 10,
    license: "Apache-2.0",
    attribution: "Uses Nara Mini v1 by Nara contributors, a Kokoro-based Burmese and English speech model. \
                  https://naraaudio.app — https://huggingface.co/YeeNyunn/nara-mini-v1. \
                  Licensed under Apache 2.0; see the accompanying LICENSE and NOTICE.",
    description: "Fast on any CPU · Burmese only",
    languages: "Burmese",
    speed_class: "Fast on CPU",
    presets: &[
        PresetVoice { id: "shoon", name: "Shoon", file: "" },
        PresetVoice { id: "thazin", name: "Thazin", file: "" },
        PresetVoice { id: "ko-banyar", name: "Ko Banyar", file: "" },
        PresetVoice { id: "htet-myat", name: "Htet Myat", file: "" },
    ],
};

const fn neutts_file(path: &'static str, size: u64, sha256: &'static str) -> RemoteFile {
    RemoteFile { path, size, sha256, repo: NEUTTS_BASE_URL, repo_type: RepoType::Url, revision: "" }
}

pub const NEUTTS: ModelSpec = ModelSpec {
    id: "neutts-mini-1",
    display_name: "NeuTTS Mini 1",
    repo: NEUTTS_REPO,
    backends: &[(
        "neutts",
        BackendFiles {
            repo: NEUTTS_REPO,
            revision: "main",
            // Both voices are small and share the model: one download adds them all.
            common: &[
                neutts_file("LICENSE", 11078, "bd94b97b12bd2f5f70a2d54b51e74a4a9cc057f18684f51492b51f2a8fef2fe9"),
                neutts_file("nora.mtv", 88424, "1e4c43d6a50ba9e9f0c074ce9383d772e352a80f75b6c2a681a1a3d8073fb361"),
                neutts_file("arthur.mtv", 57572, "695b56bd17746bbe4a361a767b16325086f1c80012b412a7e71ca403f6152b65"),
                neutts_file(
                    "neutts-decoder-q8_0.gguf",
                    24452704,
                    "3d08dd4dc9ba827b15aa14dc6e3f84bf5fee78d72f4e70ceb204090025bdc72d",
                ),
                neutts_file(
                    "neutts-backbone-q8_0.gguf",
                    54083840,
                    "03385d49ed39ff33cb560cb996b4d687c2bd504d9f9cc4bc1e829ee6deb7c119",
                ),
            ],
            groups: &[],
            group_mode: GroupMode::Any,
        },
    )],
    sample_rate: 24000,
    voice_kind: VoiceKind::Preset,
    // One call speaks at most 30 seconds, which 240 characters stay well under.
    max_segment_chars: 240,
    target_segment_chars: 110,
    merge_below: 20,
    license: "NeuTTS Open License 1.1",
    attribution: "NeuTTS Mini 1 by Neuphonic, under the NeuTTS Open License 1.1. \
                  https://huggingface.co/neuphonic/neutts-mini-1. \
                  Nora is made from a FLEURS recording by Google, and Arthur from the VCTK Corpus by the \
                  University of Edinburgh, both CC BY 4.0.",
    description: "Fast on any CPU · English only",
    languages: "English",
    speed_class: "Fast on CPU",
    presets: &[
        PresetVoice { id: "nora", name: "Nora", file: "nora.mtv" },
        PresetVoice { id: "arthur", name: "Arthur", file: "arthur.mtv" },
    ],
};

/// Every model, in display order.
pub const MODELS: &[&ModelSpec] = &[&NARA, &HOWARD, &NEUTTS];

pub fn get(model_id: &str) -> Option<&'static ModelSpec> {
    MODELS.iter().copied().find(|m| m.id == model_id)
}

pub fn ids() -> Vec<&'static str> {
    MODELS.iter().map(|m| m.id).collect()
}

pub fn is_apple_silicon() -> bool {
    cfg!(all(target_os = "macos", target_arch = "aarch64"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_sizes() {
        let g = HOWARD.backend("gguf").unwrap();
        assert_eq!(g.files(Some(&["Q4_K_M"])).len(), 4);
        assert_eq!(HOWARD.backend("mlx").unwrap().common.len(), 14);
        assert_eq!(HOWARD.backend("mlx").unwrap().common[13], HOWARD_VOICE_MALE);
        let n = NARA.backend("onnx").unwrap();
        assert_eq!(n.files(None).len(), 2 + 12);
        assert_eq!(n.size(Some(&["shoon"])), 11358 + 604 + 78268090 + 111686677 + 40669);
        assert_eq!(n.group("thazin").unwrap()[2].path, "onnx/thazin/voice.json");
    }
}
