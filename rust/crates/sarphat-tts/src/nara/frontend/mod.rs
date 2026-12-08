//! Nara Mini v1 text frontend: a Rust port of the frontend vendored in
//! `sarphat/tts/nara_frontend` (from https://huggingface.co/YeeNyunn/nara-mini-v1,
//! revision 3bb67349, folder `frontend/`; Apache-2.0, Nara contributors — see
//! `data/LICENSE` and `data/NOTICE`). The lexicon and mined-rule TSVs are the
//! upstream files, unmodified; the tables in `tables.rs` are generated from the
//! Python sources. English (Misaki / eSpeak) is not ported: Sarphat runs Nara
//! Burmese-only and handles Latin text in `latin.rs`.
//!
//! Output must match the Python frontend exactly (tests/nara_frontend.rs).

pub mod char_map;
pub mod g2p;
pub mod latin;
pub mod numbers;
mod tables;

use sarphat_core::py;

pub use latin::{strip_latin, to_phonemes, EnglishWords};
pub use numbers::verbalize;

/// Burmese text → Nara model characters, space separated (`nara_frontend.phonemize`).
pub fn phonemize(text: &str) -> String {
    let (phon, _errors) = g2p::g2p(text, g2p::Lexicon::builtin());
    let mut out: Vec<String> = Vec::new();
    for tok in py::split(&phon) {
        if matches!(tok, "," | "." | "?" | "!") {
            out.push(tok.into());
        } else if tok.contains('-') || char_map::rhyme_split(tok).is_some() {
            if tok.contains('-') {
                if let Some(c) = char_map::syl_to_chars(tok) {
                    out.push(c);
                }
            } else {
                out.push(tok.into());
            }
        } else if g2p::has_en_char(tok) {
            out.push(tok.into());
        } else if tok.chars().next().is_some_and(|c| py::is_word(c) && !py::is_decimal(c)) {
            if let Some(c) = char_map::syl_to_chars(tok) {
                out.push(c);
            }
        }
    }
    out.join(" ")
}

/// Nara's model input for a piece of text: phoneme characters mapped through the
/// voice's vocabulary, unknown characters dropped (`NaraEngine.tokens_for`).
pub fn tokens_for(text: &str, mode: EnglishWords, vocab: &impl Fn(char) -> Option<i64>) -> Vec<i64> {
    to_phonemes(text, mode).chars().filter_map(vocab).collect()
}
