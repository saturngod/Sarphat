//! Passage splitter: one segment per sentence; long sentences break at the
//! first clause mark (၊) or phrase particle after the target length, past the
//! hard limit at spaces, then word boundaries. Port of
//! `sarphat/text/splitter.py` (itself a port of the Swift `PassageSplitter`).
//!
//! Lengths are code points, the text is walked by extended grapheme cluster,
//! and returned spans are code-point offsets, all as in Python.

use std::{collections::HashSet, sync::OnceLock};

use regex::Regex;
use unicode_properties::{GeneralCategoryGroup, UnicodeGeneralCategory};
use unicode_segmentation::UnicodeSegmentation;

use super::words::WordBreaks;
use crate::py::{self, is_space, CharIndex};

pub const DEFAULT_MAX_CHARACTERS: usize = 140;
/// Past this length a long sentence breaks at the first natural pause.
pub const DEFAULT_TARGET_CHARACTERS: usize = 50;
/// Pause after a segment inside a paragraph / at a paragraph end (seconds).
pub const SENTENCE_PAUSE: f64 = 1.0 / 6.0;
pub const PARAGRAPH_PAUSE: f64 = 0.5;

const CLOSERS: &[char] = &['”', '’', '"', '\'', ')', ']', '】', '»'];

pub const PHRASE_PARTICLES: &[&str] = &[
    "သောကြောင့်",
    "သဖြင့်",
    "သော်လည်း",
    "သော်",
    "ကြောင့်",
    "ပြီးနောက်",
    "ပြီးလျှင်",
    "ပြီး",
    "လျှင်",
    "၍",
    "ရာတွင်",
    "ရာ၌",
    "ရာ",
    "စဉ်",
    "အခါ",
    "တွင်",
    "၌",
    "မှာ",
    "သည်",
    "ကို",
    "နှင့်",
    "လည်း",
    "၏",
    "မှ",
    "ဖြင့်",
    "အတွက်",
    "ပေမယ့်",
    "ဆိုရင်",
    "ရင်",
    "တော့",
    "လို့",
];

pub const ATTACHED_PARTICLES: &[&str] = &[
    "သည်",
    "ကို",
    "၏",
    "နှင့်",
    "မှ",
    "တွင်",
    "၌",
    "များ",
    "ကြောင့်",
    "လည်း",
    "၍",
    "ဖြင့်",
    "သော",
    "မည်",
    "ပါ",
    "တယ်",
    "မယ်",
    "ပြီ",
    "သို့",
    "အား",
    "ရဲ့",
    "မှာ",
    "နဲ့",
];

const NEVER_FINAL: &[&str] = &[
    "mr", "mrs", "ms", "dr", "prof", "sr", "jr", "st", "mt", "rev", "hon", "gen", "col", "capt", "lt", "sgt", "gov",
    "pres", "sen", "rep", "e.g", "i.e", "cf", "vs", "approx", "no", "nos", "vol", "fig", "figs", "p", "pp", "ch",
    "sec", "dept", "est", "ft", "in", "lb", "oz", "km", "kg",
];

const MAYBE_FINAL: &[&str] = &[
    "etc", "a.m", "p.m", "inc", "ltd", "co", "corp", "jan", "feb", "mar", "apr", "jun", "jul", "aug", "sep", "sept",
    "oct", "nov", "dec",
];

/// Line separators that end an abbreviation lookahead (`"\r\n  \x0b\x0c\x85"`).
const LINE_SEPS: &[char] = &['\r', '\n', '\u{2028}', '\u{2029}', '\u{0b}', '\u{0c}', '\u{85}'];

#[derive(Debug, Clone, Copy)]
pub struct SplitOptions {
    pub max_characters: usize,
    pub target_characters: usize,
    pub words: WordBreaks,
}

impl Default for SplitOptions {
    fn default() -> Self {
        Self {
            max_characters: DEFAULT_MAX_CHARACTERS,
            target_characters: DEFAULT_TARGET_CHARACTERS,
            words: WordBreaks::from_env(),
        }
    }
}

impl SplitOptions {
    pub fn with_max(mut self, max: usize) -> Self {
        self.max_characters = max;
        self
    }
}

fn is_punct(c: char) -> bool {
    c.general_category_group() == GeneralCategoryGroup::Punctuation
}

fn clause_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r#"[၊,;]+[”’"'\)\]】»]*"#).unwrap())
}

fn quotative_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^\s*(?:လို့|ဟု|ဆို)").unwrap())
}

/// `_SENTENCE_MARK.finditer`: `[။]+CLOSE | [.?!]+CLOSE(?=\s|\Z) | \r\n | [\r\n]`,
/// over code points. Returns (start, end) pairs.
fn sentence_marks(t: &[char]) -> Vec<(usize, usize)> {
    let n = t.len();
    let closers = |mut j: usize| {
        while j < n && CLOSERS.contains(&t[j]) {
            j += 1;
        }
        j
    };
    let mut out = Vec::new();
    let mut i = 0;
    while i < n {
        let c = t[i];
        if c == '။' {
            let mut j = i;
            while j < n && t[j] == '။' {
                j += 1;
            }
            let j = closers(j);
            out.push((i, j));
            i = j;
        } else if matches!(c, '.' | '?' | '!') {
            let mut j = i;
            while j < n && matches!(t[j], '.' | '?' | '!') {
                j += 1;
            }
            let j = closers(j);
            // Backtracking cannot help: a shorter match is followed by . ? ! or a closer.
            if j == n || py::is_space(t[j]) {
                out.push((i, j));
                i = j;
            } else {
                i += 1;
            }
        } else if c == '\r' && i + 1 < n && t[i + 1] == '\n' {
            out.push((i, i + 2));
            i += 2;
        } else if c == '\r' || c == '\n' {
            out.push((i, i + 1));
            i += 1;
        } else {
            i += 1;
        }
    }
    out
}

/// True when the text before `pos` ends with a phrase particle (trailing
/// spaces ignored) whose first character sits where `word_start` allows: a
/// particle must not be the tail of a longer word, as ရာ is in အရာ|ဝတ္ထု.
fn ends_with_phrase_particle(t: &[char], pos: usize, word_start: impl Fn(usize) -> bool) -> bool {
    let s: String = t[pos.saturating_sub(24)..pos].iter().collect();
    let word = py::rstrip(&s);
    let end = pos - (s.chars().count() - word.chars().count());
    PHRASE_PARTICLES.iter().any(|p| word.ends_with(p) && word_start(end - p.chars().count()))
}

/// True when `pos` cuts a longer particle in two, as in ပြီး|နောက် or
/// သော်|လည်း: the shorter particle before `pos` is not where the phrase ends.
/// The longer particle must itself end a word (ပြီး|နောက်ဆုံး, "and finally",
/// still breaks after ပြီး); `word_end` says whether a position does.
fn inside_phrase_particle(t: &[char], pos: usize, word_end: impl Fn(usize) -> bool) -> bool {
    PHRASE_PARTICLES.iter().any(|p| {
        let p: Vec<char> = p.chars().collect();
        (1..p.len()).any(|k| {
            let end = pos + p.len() - k;
            t[..pos].ends_with(&p[..k]) && t[pos..].starts_with(&p[k..]) && word_end(end)
        })
    })
}

/// Future/relative verb suffixes (တော့|မည့်, "about to"): bound to the verb
/// before them, so a segment never starts with one. မည်သူ ("who") and the
/// like are words of their own.
fn starts_with_bound_suffix(rest: &[char]) -> bool {
    const SUFFIXES: &[&str] = &["မည့်", "မယ့်", "မည်", "မယ်"];
    const NOT_AFTER: &[&str] = &["သူ", "သည့်", "သည်", "သို့", "မျှ", "ကဲ့", "ရွေ့"];
    let s: String = rest.iter().collect();
    SUFFIXES.iter().any(|p| s.strip_prefix(p).is_some_and(|after| !NOT_AFTER.iter().any(|w| after.starts_with(w))))
}

fn starts_with_attached_particle(rest: &[char]) -> bool {
    let s: String = rest.iter().collect();
    let rest = py::lstrip(&s);
    for p in ATTACHED_PARTICLES {
        if let Some(after) = rest.strip_prefix(p) {
            match after.chars().next() {
                None => return true,
                Some(a) if is_space(a) || is_punct(a) || a == '၊' || a == '။' => return true,
                _ => {}
            }
        }
    }
    false
}

/// True when a "." sentence mark is really the period of an abbreviation or an initial.
fn is_abbreviation(t: &[char], start: usize, end: usize) -> bool {
    let mark = &t[start..end];
    if mark.first() != Some(&'.') || mark.iter().any(|&c| c != '.') {
        return false;
    }
    let mut i = start;
    while i > 0 && t[i - 1].is_ascii() && (t[i - 1].is_ascii_alphabetic() || t[i - 1] == '.') {
        i -= 1;
    }
    let token: String = t[i..start].iter().collect::<String>().to_lowercase();
    if token.is_empty() {
        return false;
    }
    let mut j = end;
    while j < t.len() && is_space(t[j]) && !LINE_SEPS.contains(&t[j]) {
        j += 1;
    }
    let next_starts_sentence = if j >= t.len() || LINE_SEPS.contains(&t[j]) {
        true
    } else {
        let nxt = t[j];
        nxt.is_uppercase() || "\"“‘'(".contains(nxt)
    };
    if NEVER_FINAL.contains(&token.as_str()) {
        return true;
    }
    if MAYBE_FINAL.contains(&token.as_str()) {
        return !next_starts_sentence;
    }
    let is_initial = token.chars().count() == 1 && token != "i";
    // Like Swift's split(separator:), empty pieces are dropped: "u.s." → ["u", "s"].
    let is_dotted = token.contains('.') && token.split('.').filter(|p| !p.is_empty()).all(|p| p.chars().count() == 1);
    is_initial || is_dotted
}

/// Split into segments; returns code-point `(start, end)` spans into `text`,
/// each already trimmed of surrounding whitespace.
pub fn split_spans(text: &str, opts: SplitOptions) -> Vec<(usize, usize)> {
    if py::strip(text).is_empty() {
        return Vec::new();
    }
    let t: Vec<char> = text.chars().collect();
    let n = t.len();
    let ix = CharIndex::new(text);
    let words = opts.words.word_ends(text);
    let mut sentence_ends = HashSet::new();
    let mut clause_ends = HashSet::new();

    for (s, e) in sentence_marks(&t) {
        if is_abbreviation(&t, s, e) {
            continue;
        }
        let ends_in_quote = CLOSERS.contains(&t[e - 1]);
        if ends_in_quote && quotative_re().is_match(&text[ix.byte(e)..]) {
            clause_ends.insert(e);
        } else {
            sentence_ends.insert(e);
        }
    }
    for m in clause_re().find_iter(text) {
        clause_ends.insert(ix.cp(m.end()));
    }

    let mut phrase_ends = HashSet::new();
    let mut space_ends = HashSet::new();
    let mut good_word_ends = HashSet::new();
    let mut candidates: HashSet<usize> = words.clone();
    candidates.extend((0..n).filter(|&i| is_space(t[i])));
    // The syllable fallback marks every syllable as a word, so a particle inside a
    // longer word (မှာ|ကြား) would look like a phrase end. In spaced text, only
    // trust particles that end before a space; unspaced text has nothing better.
    let syllables_only = opts.words != WordBreaks::Icu;
    let spaced = syllables_only && t.iter().filter(|&&c| c == ' ').count() >= 2;
    for &pos in &candidates {
        if pos == n {
            continue;
        }
        if is_punct(t[pos]) || t[pos] == '၊' || t[pos] == '။' {
            continue;
        }
        let rest = &t[pos..(pos + 24).min(n)];
        if starts_with_attached_particle(rest) || starts_with_bound_suffix(rest) {
            continue;
        }
        good_word_ends.insert(pos);
        if is_space(t[pos]) || (pos > 0 && is_space(t[pos - 1])) {
            space_ends.insert(pos);
        }
        if ends_with_phrase_particle(&t, pos, |start| {
            syllables_only
                || start == 0
                || is_space(t[start - 1])
                || is_punct(t[start - 1])
                || t[start - 1] == '၊'
                || t[start - 1] == '။'
                || words.contains(&start)
        }) && !inside_phrase_particle(&t, pos, |end| {
            end == n
                || is_space(t[end])
                || is_punct(t[end])
                || t[end] == '၊'
                || t[end] == '။'
                || (!syllables_only && words.contains(&end))
        }) && (!spaced || is_space(t[pos]) || (pos > 0 && is_space(t[pos - 1])))
        {
            phrase_ends.insert(pos);
        }
    }

    let starts: Vec<usize> = text.grapheme_indices(true).map(|(b, _)| ix.cp(b)).collect();
    let count = starts.len();
    let pos_of = |k: usize| if k < count { starts[k] } else { n };

    let mut spans = Vec::new();
    let mut start = 0;
    while start < count {
        let mut nxt = start;
        let mut length = 0;
        let (mut sentence, mut clause, mut phrase, mut space, mut word, mut any_word) =
            (start, start, start, start, start, start);
        while nxt < count {
            let char_len = pos_of(nxt + 1) - pos_of(nxt);
            if length + char_len > opts.max_characters {
                break;
            }
            length += char_len;
            nxt += 1;
            let end = pos_of(nxt);
            if sentence_ends.contains(&end) {
                sentence = nxt;
            }
            if clause_ends.contains(&end) {
                clause = nxt;
            }
            if phrase_ends.contains(&end) {
                phrase = nxt;
            }
            if space_ends.contains(&end) {
                space = nxt;
            }
            if good_word_ends.contains(&end) {
                word = nxt;
            }
            if words.contains(&end) {
                any_word = nxt;
            }
            if sentence > start {
                break; // never carry past a sentence end
            }
            // Long enough: stop at the first natural pause rather than the last one.
            if length >= opts.target_characters && nxt < count && (clause == nxt || phrase == nxt) {
                break;
            }
        }
        if nxt == start {
            nxt = start + 1; // a single oversized grapheme
        }
        let stop = if sentence > start {
            sentence
        } else if nxt == count {
            nxt
        } else {
            let minimum = start + 1.max((nxt - start) / 3);
            [clause, phrase, space, word]
                .into_iter()
                .find(|&b| b >= minimum)
                .or_else(|| [clause, phrase, space, word, any_word].into_iter().find(|&b| b > start))
                .unwrap_or(nxt)
        };
        let (mut a, mut b) = (pos_of(start), pos_of(stop));
        while a < b && is_space(t[a]) {
            a += 1;
        }
        while b > a && is_space(t[b - 1]) {
            b -= 1;
        }
        if b > a {
            spans.push((a, b));
        }
        start = stop;
    }
    spans
}

/// Split stripped text into segment strings.
pub fn split(text: &str, opts: SplitOptions) -> Vec<String> {
    let s = py::strip(text);
    split_spans(s, opts).into_iter().map(|(a, b)| py::slice(s, a, b).to_string()).collect()
}

#[derive(Debug, Clone, PartialEq)]
pub struct Segment {
    pub index: usize,
    pub paragraph: usize,
    pub text: String,
    /// Code-point offsets of the segment inside its paragraph's text.
    pub char_start: usize,
    pub char_end: usize,
    /// Silence after this segment in seconds (sentence or paragraph pause).
    pub pause_after: f64,
}

pub fn paragraphs_of(text: &str) -> Vec<String> {
    py::splitlines(text).into_iter().map(py::strip).filter(|p| !p.is_empty()).map(str::to_string).collect()
}

/// Split by paragraph first so the reader keeps the page layout.
///
/// `merge_below > 0` joins a piece shorter than that many code points with the
/// next piece of the same paragraph when the result still fits.
pub fn make_segments(text: &str, opts: SplitOptions, merge_below: usize) -> Vec<Segment> {
    let mut result = Vec::new();
    for (p, paragraph) in paragraphs_of(text).iter().enumerate() {
        let mut spans = split_spans(paragraph, opts);
        if merge_below > 0 && spans.len() > 1 {
            let mut merged: Vec<(usize, usize)> = Vec::new();
            for (a, b) in spans {
                if let Some(last) = merged.last_mut() {
                    let (pa, pb) = *last;
                    if (pb - pa < merge_below || b - a < merge_below) && b - pa <= opts.max_characters {
                        *last = (pa, b);
                        continue;
                    }
                }
                merged.push((a, b));
            }
            spans = merged;
        }
        let k_last = spans.len().saturating_sub(1);
        for (k, (a, b)) in spans.into_iter().enumerate() {
            result.push(Segment {
                index: result.len(),
                paragraph: p,
                text: py::slice(paragraph, a, b).to_string(),
                char_start: a,
                char_end: b,
                pause_after: if k == k_last { PARAGRAPH_PAUSE } else { SENTENCE_PAUSE },
            });
        }
    }
    result
}

/// How a model wants its text segmented (from the model catalog).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SegmentParams {
    pub max_characters: usize,
    pub target_characters: usize,
    pub merge_below: usize,
}

/// Segment parameters for a model id, from the model catalog.
pub fn segment_params(model_id: &str) -> Option<SegmentParams> {
    crate::models::get(model_id).map(|m| m.segment_params())
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = "ရည်ရွယ်ဖန်တီးထားခြင်းဖြစ်သည်။ မညီမညာ လှေကားထစ်များပေါ်တွင် နှစ်ကြိမ်တိုင်တိုင် ခြေချော်လဲမလို ဖြစ်သွားပြီးနောက် “ရည်ရွယ်ချက် အောင်မြင်သွားပြီပဲ” ဟု လန်ဂ်ဒန် ဆုံးဖြတ်ချက် ချလိုက်မိသည်။";

    #[test]
    fn longer_particle_is_not_cut_inside() {
        for words in [WordBreaks::Icu, WordBreaks::Syllable] {
            let opts = SplitOptions { words, ..Default::default() };
            let parts = split(TEXT, opts);
            for p in &parts {
                assert!(!p.starts_with("နောက်"), "{words:?}: {parts:?}");
            }
        }
    }

    #[test]
    fn particle_followed_by_another_word_still_breaks() {
        // ပြီး + နောက်ဆုံး ("finally") is not the particle ပြီးနောက်.
        let opts = SplitOptions { words: WordBreaks::Syllable, max_characters: 60, target_characters: 20 };
        let text = "ဖတ်ရခက်ခဲသော်လည်းဆက်လက်ဖတ်ရှုရန်ကြိုးစားခဲ့ပြီးနောက်ဆုံးတွင်နားလည်သွားခဲ့သည်။";
        assert!(split(text, opts).iter().any(|p| p.starts_with("နောက်ဆုံး")));
    }

    #[test]
    fn future_suffix_stays_with_its_verb() {
        let text = "“ဟာ… မဟုတ်ဘူးမလား” ဟု ထိုသူက ဟန်ဆောင်ပန်ဆောင် လဲကျတော့မည့်အမူအရာ လုပ်ပြလိုက်သည်။";
        for words in [WordBreaks::Icu, WordBreaks::Syllable] {
            for (max, target) in [(140, 50), (60, 20), (40, 15)] {
                let parts = split(text, SplitOptions { words, max_characters: max, target_characters: target });
                assert!(parts.iter().all(|p| !p.starts_with("မည့်")), "{words:?}: {parts:?}");
            }
        }
    }

    #[test]
    fn particle_inside_a_word_does_not_break() {
        // ရာ ends the noun အရာ ("thing"); it is not the particle ရာ.
        let text = "လှေကားအောက်ခြေသို့ အရောက်တွင်မူ ရှေ့တည့်တည့်၌ ဟီးထလျက် ရှိနေသော ရောမအရာဝတ္ထုကြီးကို ငေးကြည့်ရင်း လန်ဂ်ဒန်မှာ ရုတ်တရက် ခြေလှမ်းတုံ့သွားမိသည်။";
        for words in [WordBreaks::Icu, WordBreaks::Syllable] {
            let parts = split(text, SplitOptions { words, ..Default::default() });
            assert!(parts.iter().all(|p| !p.starts_with("ဝတ္ထု")), "{words:?}: {parts:?}");
        }
    }
}
