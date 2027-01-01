//! TTS model catalog and downloads (no inference: that is `sarphat-tts`).

pub mod catalog;
pub mod download;

pub use catalog::{
    get, BackendFiles, GroupMode, ModelSpec, PresetVoice, RemoteFile, VoiceKind, HOWARD, MODELS, NARA, NEUTTS,
};
pub use download::{DownloadError, Progress};
