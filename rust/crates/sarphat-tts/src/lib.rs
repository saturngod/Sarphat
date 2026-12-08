//! Sarphat TTS: engines (Nara on ONNX Runtime, Howard GGUF via the resident
//! `sarphat-tts-server`; Howard MLX on Apple silicon via `sarphat-mlx-server`), the single inference worker, and audio helpers.

pub mod audio;
pub mod engine;
pub mod exporter;
pub mod howard;
pub mod howard_mlx;
pub mod nara;
pub mod reader;
#[doc(hidden)]
pub mod testing;
pub mod worker;

pub use engine::{create_engine, CancelToken, Engine, EngineError, EngineOptions, ModelKey, Voice, VoiceKind};
pub use worker::{Priority, Worker};
