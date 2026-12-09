//! Sarphat's own Latin handling before Nara's Burmese `phonemize` (port of
//! `sarphat/tts/nara_frontend/latin.py`), plus romanized-name detection
//! (`nara_names.py`). Python's lookarounds and `\b` are done by hand.

use std::sync::OnceLock;

use regex::Regex;
use sarphat_core::py;

use super::{
    numbers::tidy,
    phonemize,
    tables::{AMBIG, LETTER_NAMES, NAME_MAP},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EnglishWords {
    /// Drop all Latin text.
    Skip,
    /// Spell short all-caps acronyms with Burmese letter names, drop other Latin.
    #[default]
    Spell,
}

impl EnglishWords {
    pub fn parse(s: &str) -> Self {
        if s == "skip" {
            Self::Skip
        } else {
            Self::Spell
        }
    }
}

pub fn has_latin(text: &str) -> bool {
    text.chars().any(|c| c.is_ascii_alphabetic())
}

fn spell(acronym: &str) -> String {
    acronym
        .chars()
        .filter_map(|c| LETTER_NAMES.iter().find(|(k, _)| k.starts_with(c)).map(|(_, v)| *v))
        .collect::<Vec<_>>()
        .join(" ")
}

/// `(?<![A-Za-z])[A-Z]{2,5}(?![A-Za-z])` → spelled: matches exactly the maximal
/// ASCII-letter runs that are 2–5 capitals.
fn spell_acronyms(text: &str) -> String {
    let c: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < c.len() {
        if c[i].is_ascii_alphabetic() {
            let mut j = i;
            while j < c.len() && c[j].is_ascii_alphabetic() {
                j += 1;
            }
            let run: String = c[i..j].iter().collect();
            if (2..=5).contains(&run.len()) && run.chars().all(|x| x.is_ascii_uppercase()) {
                out.push(' ');
                out.push_str(&spell(&run));
                out.push(' ');
            } else {
                out.push_str(&run);
            }
            i = j;
        } else {
            out.push(c[i]);
            i += 1;
        }
    }
    out
}

fn latin_run_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"[A-Za-z][A-Za-z'’\-.]*").unwrap())
}

pub fn strip_latin(text: &str, mode: EnglishWords) -> String {
    if !has_latin(text) {
        return text.to_string();
    }
    let t = if mode == EnglishWords::Spell { spell_acronyms(text) } else { text.to_string() };
    tidy(&latin_run_re().replace_all(&t, " "))
}

/// `\b[A-Z][a-z]+\b|\bU\b` with Python's `\w`: (start, end) code-point spans.
pub(crate) fn name_words(c: &[char]) -> Vec<(usize, usize)> {
    let word = |i: usize| i < c.len() && py::is_word(c[i]);
    let mut out = Vec::new();
    let mut p = 0;
    while p < c.len() {
        if c[p].is_ascii_uppercase() && (p == 0 || !py::is_word(c[p - 1])) {
            let mut e = p + 1;
            while e < c.len() && c[e].is_ascii_lowercase() {
                e += 1;
            }
            if e > p + 1 && !word(e) {
                out.push((p, e));
                p = e;
                continue;
            }
            if c[p] == 'U' && !word(p + 1) {
                out.push((p, p + 1));
                p += 1;
                continue;
            }
        }
        p += 1;
    }
    out
}

fn name_phonemes(w: &str) -> Option<&'static str> {
    NAME_MAP.iter().find(|(k, _)| *k == w).map(|(_, v)| *v)
}

/// Romanized Burmese names to keep: known words, and the ambiguous ones only
/// next to another known name.
fn kept_names(c: &[char]) -> Vec<(usize, usize, &'static str)> {
    let words = name_words(c);
    let lower = |(a, b): (usize, usize)| c[a..b].iter().collect::<String>().to_lowercase();
    let known = |i: usize| name_phonemes(&lower(words[i])).is_some();
    let gap_empty = |a: usize, b: usize| c[a..b].iter().all(|&x| py::is_space(x));
    let mut keep = Vec::new();
    for (i, &w) in words.iter().enumerate() {
        let lw = lower(w);
        let Some(ph) = name_phonemes(&lw) else { continue };
        if AMBIG.contains(&lw.as_str()) {
            let prev_ok = i > 0 && known(i - 1) && gap_empty(words[i - 1].1, w.0);
            let next_ok = i + 1 < words.len() && known(i + 1) && gap_empty(w.1, words[i + 1].0);
            if !(prev_ok || next_ok) {
                continue;
            }
        }
        keep.push((w.0, w.1, ph));
    }
    keep
}

/// Names → private-use placeholders (U+E100…), so Latin stripping keeps them.
fn protect_names(text: &str) -> (String, Vec<&'static str>) {
    let c: Vec<char> = text.chars().collect();
    let mut phonemes = Vec::new();
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    for (a, b, ph) in kept_names(&c).into_iter().take(255) {
        out.extend(&c[last..a]);
        out.push(' ');
        out.push(char::from_u32(0xE100 + phonemes.len() as u32).unwrap());
        out.push(' ');
        phonemes.push(ph);
        last = b;
    }
    out.extend(&c[last..]);
    (out, phonemes)
}

/// Burmese-only Nara pipeline after number verbalization: names → placeholders,
/// strip/spell Latin, `phonemize` each Burmese run, splice the names back.
pub fn to_phonemes(text: &str, mode: EnglishWords) -> String {
    let (protected, names) = protect_names(text);
    let cleaned = strip_latin(&protected, mode);
    let mut parts: Vec<String> = Vec::new();
    let mut chunk = String::new();
    for ch in cleaned.chars() {
        if ('\u{e100}'..='\u{e1ff}').contains(&ch) {
            if !py::strip(&chunk).is_empty() {
                parts.push(phonemize(&chunk));
            }
            chunk.clear();
            if let Some(n) = names.get(ch as usize - 0xE100) {
                parts.push(n.to_string());
            }
        } else {
            chunk.push(ch);
        }
    }
    if !py::strip(&chunk).is_empty() {
        parts.push(phonemize(&chunk));
    }
    parts.retain(|p| !p.is_empty());
    parts.join(" ")
}
