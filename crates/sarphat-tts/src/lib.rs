//! Sarphat TTS: engines (Nara on ONNX Runtime, Howard GGUF via the resident
//! `sarphat-tts-server`; Howard on MLX in-process on Apple silicon; NeuTTS on its own C runtime), the single inference worker, and audio helpers.

pub mod audio;
pub mod engine;
pub mod exporter;
pub mod howard;
pub mod howard_mlx;
pub mod nara;
pub mod neutts;
pub mod reader;
#[doc(hidden)]
pub mod testing;
pub mod worker;

pub use engine::{create_engine, CancelToken, Engine, EngineError, EngineOptions, ModelKey, Voice, VoiceKind};
pub use worker::{Priority, Worker};
