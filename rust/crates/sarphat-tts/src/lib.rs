//! Sarphat TTS: engines (Nara on ONNX Runtime, Howard GGUF via the resident
//! `sarphat-tts-server`), the single inference worker, and audio helpers.

pub mod audio;
pub mod engine;
pub mod howard;
pub mod nara;
pub mod worker;

pub use engine::{create_engine, CancelToken, Engine, EngineError, EngineOptions, ModelKey, Voice, VoiceKind};
pub use worker::{Priority, Worker};
