//! Burmese grapheme → phoneme rules: a port of Nara's `g2p_my.py` (Apache-2.0,
//! Nara contributors). Python semantics are kept: lengths and indices are code
//! points, and lexicon keys are tried longest first in file order.

use std::{collections::HashSet, sync::OnceLock};

use indexmap::IndexMap;
use regex::Regex;
use sarphat_core::py;

use super::tables::*;

const ASAT: char = '\u{103a}';
/// Stands for `ော်` / `ေါ်` (the creaky-free "aw" rhyme) inside g2p.
const AW: char = '\u{e001}';
const AW_STR: &str = "\u{e001}";
pub(crate) const T_MID: &str = "\u{2e7}"; // ˧
pub(crate) const T_HIGH: &str = "\u{2e5}"; // ˥
pub(crate) const T_CREAKY: &str = "\u{2c0}"; // ˀ
const SCHWA: &str = "\u{259}"; // ə

fn lookup<'a, V: Copy>(table: &'a [(&'a str, V)], key: &str) -> Option<V> {
    table.iter().find(|(k, _)| *k == key).map(|(_, v)| *v)
}

fn is_cons(c: char) -> bool {
    ('\u{1000}'..='\u{1021}').contains(&c)
}

fn is_indep(c: char) -> bool {
    ('\u{1023}'..='\u{1027}').contains(&c) || c == '\u{1029}' || c == '\u{102a}'
}

fn is_cons_or_indep(c: char) -> bool {
    is_cons(c) || is_indep(c)
}

/// Vowel signs, medials, asat, tone marks (`_MIDSYL`).
fn is_midsyl(c: char) -> bool {
    matches!(c, '\u{102b}'..='\u{1032}' | '\u{1036}'..='\u{1038}' | '\u{103a}'..='\u{103e}')
}

fn stack_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new("([\u{1000}-\u{1021}])\u{1039}").unwrap())
}

pub fn normalize(text: &str) -> String {
    let mut t = text.replace(['\u{200b}', '\u{feff}'], "");
    t = t.replace("\u{1037}\u{103a}", "\u{103a}\u{1037}");
    t = t.replace("\u{101e}\u{103c}\u{1031}\u{102c}\u{103a}", "\u{102a}");
    t = t.replace("\u{101e}\u{103c}", "\u{1029}");
    for (a, b) in INDEP_TO_A {
        t = t.replace(a, b);
    }
    t = t.replace("\u{1004}\u{103a}\u{1039}", "\u{1004}\u{103a}"); // kinzi
    t = stack_re().replace_all(&t, "${1}\u{103a}").into_owned();
    t = t.replace('\u{103f}', "\u{101e}\u{103a}\u{101e}");
    t = t.replace(
        "\u{104e}\u{1004}\u{103a}\u{1038}",
        "\u{101c}\u{100a}\u{103a}\u{1038}\u{1000}\u{1031}\u{102c}\u{1004}\u{103a}\u{1038}",
    );
    t.replace('\u{104c}', "\u{1014}\u{103e}\u{102d}\u{102f}\u{1000}\u{103a}")
        .replace('\u{104d}', "\u{101b}\u{103d}\u{1031}\u{1037}")
        .replace('\u{104f}', "\u{1021}\u{102d}")
}

fn replace_aw(s: &str) -> String {
    s.replace("\u{1031}\u{102c}\u{103a}", AW_STR).replace("\u{1031}\u{102b}\u{103a}", AW_STR)
}

pub fn split_syllables(text: &str) -> Vec<String> {
    let t: Vec<char> = text.chars().collect();
    let n = t.len();
    let (mut out, mut cur) = (Vec::new(), String::new());
    let mut i = 0;
    while i < n {
        let ch = t[i];
        if is_cons_or_indep(ch) {
            let is_final = i + 1 < n && t[i + 1] == ASAT;
            if !cur.is_empty() && !is_final {
                out.push(std::mem::take(&mut cur));
            }
            cur.push(ch);
            i += 1;
        } else if is_midsyl(ch) || ch == AW {
            cur.push(ch);
            i += 1;
        } else {
            if !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
            if ch.is_ascii_alphabetic() {
                // [A-Za-z][A-Za-z']*
                let mut j = i + 1;
                while j < n && (t[j].is_ascii_alphabetic() || t[j] == '\'') {
                    j += 1;
                }
                out.push(t[i..j].iter().collect());
                i = j;
                continue;
            }
            out.push(ch.to_string());
            i += 1;
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

fn syllable_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(concat!(
            "^([\u{1000}-\u{1021}])([\u{103b}-\u{103e}]*)([\u{102b}-\u{1032}]*)",
            "(?:([\u{1000}-\u{1021}])\u{103a})?(\u{1036}?)(\u{1037}?)(\u{1038}?)(\u{1037}?)\\z"
        ))
        .unwrap()
    })
}

fn final_class(c: char) -> Option<&'static str> {
    FINAL_CLASSES.iter().find(|(_, chars)| chars.contains(c)).map(|(k, _)| *k)
}

/// One written syllable → `onset[-medial]-rhyme[-tone]`, or `None` (`SylParseError`).
pub fn parse_syllable(s: &str) -> Option<String> {
    if let Some((o, r, t)) = lookup(INDEP_SYL, s) {
        return Some(format!("{o}-{r}-{t}"));
    }
    let m = syllable_re().captures(s)?;
    let g = |i: usize| m.get(i).map_or("", |x| x.as_str());
    let (base, meds, vows, fin, anusvara) = (g(1), g(2), g(3), m.get(4).map(|x| x.as_str()), g(5));
    let (dot, visarga) = (!g(6).is_empty() || !g(8).is_empty(), !g(7).is_empty());
    let mut onset: &str = lookup(ONSET, base)?;
    let mut medial = String::new();
    if meds.contains('\u{103e}') {
        onset = lookup(ASPIRATE, onset).unwrap_or(onset);
    }
    if meds.contains('\u{103b}') || meds.contains('\u{103c}') {
        if let Some(p) = lookup(VELAR_PAL, onset) {
            onset = p;
        } else if onset == "\u{14b}" {
            onset = "\u{272}";
        } else if onset == "\u{283}" || onset == "j" {
        } else {
            medial = "j".into();
        }
    }
    let mut has_w = meds.contains('\u{103d}');
    let order: Vec<char> = "\u{1031}\u{102d}\u{102e}\u{102f}\u{1030}\u{102c}\u{1032}".chars().collect();
    let rank = |c: &char| order.iter().position(|o| o == c).map_or(-1, |p| p as i64);
    let mut vk: Vec<char> = vows.replace('\u{102b}', "\u{102c}").chars().collect();
    vk.sort_by_key(rank); // stable, like Python's sorted
    let vkey: String = vk.into_iter().collect();

    let (rhyme, tone): (String, Option<&str>);
    if fin.is_some() || !anusvara.is_empty() {
        let fin_c = fin.and_then(|f| f.chars().next());
        let fc = if !anusvara.is_empty() { Some("F_N") } else { fin_c.and_then(final_class) };
        if fin_c == Some('\u{101a}') {
            (rhyme, tone) = (if vkey == "\u{102d}\u{102f}" { "o" } else { "\u{25b}" }.into(), Some(T_MID));
        } else if matches!(fin_c, Some('\u{101c}' | '\u{101f}')) {
            let (r, _) = lookup(V, &vkey)?;
            (rhyme, tone) = (r.into(), Some(T_MID));
        } else if fin_c == Some('\u{100a}') {
            (rhyme, tone) = (if vkey == "\u{1031}" { "\u{25b}" } else { "e" }.into(), Some(T_MID));
        } else {
            let fc = fc?;
            let closed = |w: &str| RHYME_CLOSED.iter().find(|((a, b), _)| *a == w && *b == fc).map(|(_, r)| *r);
            let wkey =
                if has_w && closed("\u{103d}").is_some() && vkey.is_empty() { "\u{103d}" } else { vkey.as_str() };
            if wkey == "\u{103d}" {
                has_w = false;
            }
            let mut r = closed(wkey)?;
            if base == "\u{101d}" && vkey.is_empty() {
                r = match r {
                    "a\u{294}" => "\u{28a}\u{294}",
                    "a\u{274}" => "\u{28a}\u{274}",
                    _ => r,
                };
            }
            tone = if r.ends_with('\u{294}') { None } else { Some(T_MID) };
            rhyme = r.into();
        }
    } else {
        let (r, t) = lookup(V, &vkey)?;
        (rhyme, tone) = (r.into(), Some(t));
    }
    let tone = tone.map(|t| {
        if visarga {
            T_HIGH
        } else if dot {
            T_CREAKY
        } else {
            t
        }
    });
    let mut parts = vec![onset.to_string()];
    if has_w {
        medial.push('w');
    }
    if !medial.is_empty() {
        parts.push(medial);
    }
    parts.push(rhyme);
    if let Some(t) = tone {
        parts.push(t.into());
    }
    Some(parts.join("-"))
}

pub struct Lexicon {
    /// Normalized key → phonemes, longest key first (ties in file order).
    entries: Vec<(Vec<char>, String)>,
    voicing: HashSet<(String, String)>,
    schwa: HashSet<(String, String)>,
}

impl Lexicon {
    pub fn builtin() -> &'static Lexicon {
        static L: OnceLock<Lexicon> = OnceLock::new();
        L.get_or_init(|| {
            Lexicon::parse(include_str!("data/lexicon_exceptions.tsv"), include_str!("data/mined_rules.tsv"))
        })
    }

    pub fn parse(lexicon_tsv: &str, mined_tsv: &str) -> Lexicon {
        let mut lex: IndexMap<String, String> = IndexMap::new();
        for line in py::splitlines(lexicon_tsv) {
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let mut f = line.split('\t');
            let (Some(k), Some(v)) = (f.next(), f.next()) else { continue };
            lex.insert(replace_aw(&normalize(k)), v.to_string());
        }
        let mut entries: Vec<(Vec<char>, String)> = lex.into_iter().map(|(k, v)| (k.chars().collect(), v)).collect();
        entries.sort_by_key(|(k, _)| std::cmp::Reverse(k.len()));
        let (mut voicing, mut schwa) = (HashSet::new(), HashSet::new());
        for line in py::splitlines(mined_tsv) {
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let f: Vec<&str> = line.split('\t').collect();
            if f.len() < 3 {
                continue;
            }
            let pair = (f[1].to_string(), f[2].to_string());
            if f[0] == "voicing" {
                voicing.insert(pair);
            } else {
                schwa.insert(pair);
            }
        }
        Lexicon { entries, voicing, schwa }
    }
}

fn is_classifier(s: &str) -> bool {
    CLASSIFIERS.contains(&s)
}

/// Whether `တစ်` ("one") reduces to `t-ə` before the next syllable.
fn tit_reduces(chunk: &[String], i: usize) -> bool {
    let nxt = &chunk[i + 1];
    if is_classifier(nxt) {
        return true;
    }
    if i > 0 {
        let big = [&chunk[i - 1], &chunk[i]];
        let ahead: Vec<&String> = chunk[i + 1..(i + 3).min(chunk.len())].iter().collect();
        if ahead == big {
            return false;
        }
        if i >= 3 && [&chunk[i - 3], &chunk[i - 2]] == big {
            return false;
        }
        if chunk[i - 1] == *nxt {
            return false;
        }
    }
    true
}

fn apply_mined(chunk: &[String], parses: Vec<Option<String>>, lex: &Lexicon) -> Vec<Option<String>> {
    let mut out = parses;
    for i in 0..chunk.len() {
        let Some(p) = out[i].clone() else { continue };
        let syl = &chunk[i];
        let mut parts: Vec<String> = p.split('-').map(str::to_string).collect();
        if syl == "\u{1010}\u{1005}\u{103a}" && i + 1 < chunk.len() && tit_reduces(chunk, i) {
            out[i] = Some(format!("t-{SCHWA}"));
            continue;
        }
        if i > 0 && lex.voicing.contains(&(chunk[i - 1].clone(), syl.clone())) {
            if let Some(v) = lookup(VOICE_MAP, &parts[0]) {
                parts[0] = v.to_string();
                out[i] = Some(parts.join("-"));
            }
        }
        if i + 1 < chunk.len() && lex.schwa.contains(&(chunk[i + 1].clone(), syl.clone())) {
            out[i] = Some(format!("{}-{SCHWA}", parts[0]));
        }
    }
    out
}

/// IPA-ish characters that mark a token as English (`_is_en` / `phonemize`).
pub(crate) fn has_en_char(tok: &str) -> bool {
    tok.chars().any(|c| {
        c.is_ascii_alphabetic()
            || matches!(c, '\u{e6}' | '\u{f0}' | '\u{3b8}' | '\u{14b}' | '\u{292}' | '\u{250}'..='\u{2af}')
            || matches!(c, '\u{1d7b}' | '\u{2c8}' | '\u{2cc}' | '\u{2d0}')
    })
}

fn is_punct_tok(t: &str) -> bool {
    matches!(t, "," | "." | "?" | "!")
}

/// Text → space-separated phoneme tokens, plus the syllables that did not parse.
pub fn g2p(text: &str, lex: &Lexicon) -> (String, Vec<String>) {
    let text = replace_aw(&normalize(text));
    let t: Vec<char> = text.chars().collect();
    let n = t.len();
    let mut out: Vec<String> = Vec::new();
    let mut errors: Vec<String> = Vec::new();

    let flush = |buf: &str, out: &mut Vec<String>, errors: &mut Vec<String>| {
        let mut runsyl: Vec<String> = Vec::new();
        let close_run = |runsyl: &mut Vec<String>, out: &mut Vec<String>, errors: &mut Vec<String>| {
            if runsyl.is_empty() {
                return;
            }
            let mut parses = Vec::with_capacity(runsyl.len());
            for s in runsyl.iter() {
                let p = if s == AW_STR {
                    Some(format!("\u{294}-\u{254}-{T_MID}"))
                } else if s.contains(AW) {
                    parse_syllable(&s.replace(AW, "\u{1031}\u{102c}")).map(|p| {
                        let high = format!("\u{254}-{T_HIGH}");
                        match p.strip_suffix(&high) {
                            Some(head) => format!("{head}\u{254}-{T_MID}"),
                            None => p,
                        }
                    })
                } else {
                    parse_syllable(s)
                };
                if p.is_none() {
                    errors.push(s.clone());
                }
                parses.push(p);
            }
            out.extend(apply_mined(runsyl, parses, lex).into_iter().flatten());
            runsyl.clear();
        };
        for syl in split_syllables(buf) {
            if syl.chars().next().is_some_and(is_cons_or_indep) || syl.contains(AW) {
                runsyl.push(syl);
            } else {
                close_run(&mut runsyl, out, errors);
                if let Some(p) = lookup(PUNCT, &syl) {
                    out.push(p.into());
                } else if !py::strip(&syl).is_empty() {
                    out.push(syl);
                } else {
                    out.push(" ".into());
                }
            }
        }
        close_run(&mut runsyl, out, errors);
    };

    let mut buf = String::new();
    let mut i = 0;
    while i < n {
        let hit = lex.entries.iter().find(|(k, _)| {
            let j = i + k.len();
            j <= n && t[i..j] == k[..] && !(j < n && is_midsyl(t[j]))
        });
        match hit {
            Some((k, v)) => {
                if !buf.is_empty() {
                    flush(&buf, &mut out, &mut errors);
                    buf.clear();
                }
                out.push(v.clone());
                i += k.len();
            }
            None => {
                buf.push(t[i]);
                i += 1;
            }
        }
    }
    if !buf.is_empty() {
        flush(&buf, &mut out, &mut errors);
    }

    let is_en = |tok: &str| !tok.contains('-') && has_en_char(tok);
    let mut merged: Vec<String> = Vec::new();
    for (idx, tok) in out.iter().enumerate() {
        if tok == " " {
            let nxt = out[idx + 1..].iter().find(|x| *x != " ");
            if let Some(last) = merged.last() {
                if !is_punct_tok(last) && !is_en(last) && nxt.is_none_or(|x| !is_en(x)) {
                    merged.push(",".into());
                }
            }
        } else if is_punct_tok(tok) {
            match merged.last().map(String::as_str) {
                Some(",") => *merged.last_mut().unwrap() = tok.clone(),
                Some(last @ ("." | "?" | "!")) => {
                    if tok != last {
                        merged.push(tok.clone());
                    }
                }
                _ => merged.push(tok.clone()),
            }
        } else {
            merged.push(tok.clone());
        }
    }
    while merged.last().is_some_and(|t| t == ",") {
        merged.pop();
    }
    while merged.first().is_some_and(|t| is_punct_tok(t)) {
        merged.remove(0);
    }
    (merged.join(" "), errors)
}
