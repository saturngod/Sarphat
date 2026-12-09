//! Sarphat core: everything except the UI and TTS inference.
//!
//! Ported from the Python app (`sarphat/`). Behaviour is kept identical where
//! the output is user-visible or stored (chapter text, segment boundaries,
//! JSON files), and checked against fixtures generated from the Python code
//! (`rust/tools/gen_parity_fixtures.py`).

pub mod epub;
pub mod library;
pub mod models;
pub mod paths;
pub mod py;
pub mod settings;
pub mod text;

pub use epub::{Chapter, EpubBook, EpubError};
pub use library::{BookRecord, Bookmark, Library};
pub use settings::Settings;
