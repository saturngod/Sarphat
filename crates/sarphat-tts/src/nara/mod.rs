//! Nara Mini v1 (Kokoro-based, Burmese) on ONNX Runtime.

mod engine;
pub mod frontend;
mod split;

pub use engine::{NaraEngine, MAX_TOKENS, PIECE_GAP};
pub use split::split_speech;
