//! Word-end positions for the splitter.
//!
//! * [`WordBreaks::Icu`] (default): ICU4X word segmentation in *dictionary*
//!   mode, kept only where it falls on a syllable boundary. Always available in
//!   Rust, unlike PyICU in the Python app. The LSTM model (`new_auto`) splits
//!   real words (မှာ|ကြား "instruct", ဂရု|စိုက် "take care"), which makes the
//!   splitter treat their first half as a particle; the dictionary gets them
//!   right but occasionally breaks inside a syllable (တစ်ကြော|င်း), hence the
//!   syllable filter.
//! * [`WordBreaks::Syllable`]: the Python fallback regex (one "word" per
//!   syllable). Used for exact parity tests against the Python output.
//!
//! All positions are code-point offsets.

use std::{collections::HashSet, sync::OnceLock};

use icu_segmenter::{options::WordBreakInvariantOptions, WordSegmenter};
use regex::Regex;

use crate::py::CharIndex;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WordBreaks {
    #[default]
    Icu,
    Syllable,
}

impl WordBreaks {
    /// `SARPHAT_NO_ICU=1` selects the syllable fallback, as in the Python app.
    pub fn from_env() -> Self {
        if std::env::var_os("SARPHAT_NO_ICU").is_some_and(|v| !v.is_empty()) {
            WordBreaks::Syllable
        } else {
            WordBreaks::Icu
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            WordBreaks::Icu => "icu",
            WordBreaks::Syllable => "syllable-regex",
        }
    }

    pub fn word_ends(self, text: &str) -> HashSet<usize> {
        match self {
            WordBreaks::Icu => icu_ends(text),
            WordBreaks::Syllable => syllable_ends(text),
        }
    }
}

/// Each Myanmar syllable: a consonant or independent vowel, optional stacked
/// consonant, dependent signs, then killed finals or further stacks. Plus
/// Myanmar digits, other words and numbers. Same pattern as
/// `sarphat/text/burmese_words.py`.
fn syllable_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(concat!(
            r"(?:",
            r"[\u{1000}-\u{102A}\u{103F}\u{104C}-\u{104F}\u{1050}-\u{1055}\u{105A}-\u{105D}\u{1061}\u{1065}\u{1066}\u{106E}-\u{1070}\u{1075}-\u{1081}\u{108E}]",
            r"(?:\u{1039}[\u{1000}-\u{1021}])?",
            r"[\u{102B}-\u{103E}\u{1056}-\u{1059}\u{105E}-\u{1060}\u{1062}-\u{1064}\u{1067}-\u{106D}\u{1071}-\u{1074}\u{1082}-\u{108D}\u{108F}\u{109A}-\u{109D}\u{FE00}-\u{FE0F}\u{200C}\u{200D}]*",
            r"(?:[\u{1000}-\u{1021}](?:\u{1037})?\u{103A}[\u{1037}\u{1038}]*|\u{1039}[\u{1000}-\u{1021}][\u{102B}-\u{103E}]*)*",
            r")",
            r"|[\u{1040}-\u{1049}]+",
            r"|[\p{L}\p{M}]+(?:['’][\p{L}]+)*",
            r"|\p{N}+(?:[.,]\p{N}+)*",
        ))
        .expect("syllable regex")
    })
}

fn syllable_ends(text: &str) -> HashSet<usize> {
    let ix = CharIndex::new(text);
    syllable_re().find_iter(text).map(|m| ix.cp(m.end())).collect()
}

/// Is the character just before byte offset `b` a Myanmar letter or sign?
fn ends_in_myanmar(text: &str, b: usize) -> bool {
    text[..b].chars().next_back().is_some_and(|c| {
        ('\u{1000}'..='\u{109F}').contains(&c)
            || ('\u{AA60}'..='\u{AA7F}').contains(&c)
            || ('\u{A9E0}'..='\u{A9FF}').contains(&c)
    })
}

fn icu_ends(text: &str) -> HashSet<usize> {
    static SEG: OnceLock<icu_segmenter::WordSegmenterBorrowed<'static>> = OnceLock::new();
    let seg = SEG.get_or_init(|| WordSegmenter::new_dictionary(WordBreakInvariantOptions::default()));
    let syllables = syllable_ends(text);
    let ix = CharIndex::new(text);
    let mut ends = HashSet::new();
    let mut it = seg.segment_str(text);
    while let Some(b) = it.next() {
        // Like ICU's rule status != UBRK_WORD_NONE: the segment ending here is a word.
        let cp = ix.cp(b);
        // Myanmar text: only syllable boundaries. Elsewhere (Latin, numbers) keep ICU's ends.
        if it.is_word_like() && (syllables.contains(&cp) || !ends_in_myanmar(text, b)) {
            ends.insert(cp);
        }
    }
    ends
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn syllables() {
        let mut e: Vec<_> = WordBreaks::Syllable.word_ends("မင်္ဂလာပါ").into_iter().collect();
        e.sort();
        // မင်္ဂ | လာ | ပါ
        assert_eq!(e, vec![5, 7, 9]);
    }

    #[test]
    fn icu_keeps_compound_words_and_syllables() {
        let text = "မှာကြားခဲ့သည် တစ်ကြောင်း";
        let ix = CharIndex::new(text);
        let ends = WordBreaks::Icu.word_ends(text);
        let at = |s: &str| ix.cp(text.find(s).unwrap() + s.len());
        assert!(ends.contains(&at("မှာကြား")));
        assert!(!ends.contains(&at("မှာ")));
        assert!(!ends.contains(&at("တစ်ကြော")), "no break inside a syllable");
    }

    #[test]
    fn icu_words_are_not_syllables() {
        let text = "ကျွန်တော်သည် ရန်ကုန်မြို့တွင်";
        let icu = WordBreaks::Icu.word_ends(text);
        let syl = WordBreaks::Syllable.word_ends(text);
        assert!(!icu.is_empty());
        assert!(icu.len() < syl.len(), "{icu:?} vs {syl:?}");
        assert!(icu.contains(&py_len(text)));
    }

    fn py_len(s: &str) -> usize {
        s.chars().count()
    }
}
