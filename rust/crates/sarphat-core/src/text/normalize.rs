//! Text normalization before splitting: NFC, plus Zawgyi detection.
//!
//! Zawgyi → Unicode *conversion* is not ported yet. The Python app only
//! converted when the optional PyICU extra was installed, which the packaged
//! builds did not include, so today's default behaviour is the same: detect,
//! keep the text, and let the UI warn (`zawgyi_probability`).

use unicode_normalization::UnicodeNormalization;

use super::zawgyi;

pub const ZAWGYI_THRESHOLD: f64 = 0.95;

/// Any character in U+1000–U+109F.
pub fn has_myanmar(text: &str) -> bool {
    text.chars().any(|c| ('\u{1000}'..='\u{109F}').contains(&c))
}

/// Zawgyi probability of the first 4000 code points; 0 without Myanmar text.
pub fn zawgyi_probability(text: &str) -> f64 {
    if !has_myanmar(text) {
        return 0.0;
    }
    let sample = match text.char_indices().nth(4000) {
        Some((b, _)) => &text[..b],
        None => text,
    };
    zawgyi::raw_probability(sample)
}

/// NFC-normalize. Returns the text and whether a Zawgyi conversion happened
/// (always false until conversion is ported, see the module docs).
pub fn normalize_text(text: &str) -> (String, bool) {
    (text.nfc().collect(), false)
}
