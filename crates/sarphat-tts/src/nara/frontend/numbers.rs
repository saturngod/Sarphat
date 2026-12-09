//! Number verbalization: a port of Nara's `my_numbers.py`. Python's regex
//! lookarounds and `\b` are done by hand around a lookaround-free regex.

use std::sync::OnceLock;

use regex::Regex;
use sarphat_core::py;

use super::tables::{CREAKY, DIGITS, PLACES};

fn my_digit(c: char) -> bool {
    ('\u{1040}'..='\u{1049}').contains(&c)
}

fn any_digit(c: char) -> bool {
    c.is_ascii_digit() || my_digit(c)
}

fn to_ascii(s: &str) -> String {
    s.chars().map(|c| if my_digit(c) { char::from(b'0' + (c as u32 - 0x1040) as u8) } else { c }).collect()
}

fn below_lakh(n: u64) -> String {
    let s = n.to_string();
    let len = s.len();
    let parts: Vec<(usize, usize)> =
        s.bytes().enumerate().map(|(i, b)| ((b - b'0') as usize, len - 1 - i)).filter(|(d, _)| *d != 0).collect();
    let mut words = String::new();
    for (j, &(d, place)) in parts.iter().enumerate() {
        if place == 0 {
            words.push_str(DIGITS[d]);
            continue;
        }
        let mut unit = PLACES.iter().find(|(p, _)| *p as usize == place).map(|(_, u)| *u).unwrap_or("");
        if j < parts.len() - 1 {
            unit = CREAKY.iter().find(|(k, _)| *k == unit).map_or(unit, |(_, v)| *v);
        }
        if !(d == 1 && place == 1 && j == 0) {
            words.push_str(DIGITS[d]);
        }
        words.push_str(unit);
    }
    words
}

pub fn number_words(n: u64) -> String {
    if n == 0 {
        return DIGITS[0].to_string();
    }
    if n < 100_000 {
        return below_lakh(n);
    }
    let (lakhs, rest) = (n / 100_000, n % 100_000);
    let mut out = number_words(lakhs) + "\u{101e}\u{102d}\u{1014}\u{103a}\u{1038}"; // သိန်း
    if rest > 0 {
        out += &below_lakh(rest);
    }
    out
}

fn digit_by_digit(s: &str) -> String {
    s.bytes().map(|b| DIGITS[(b - b'0') as usize]).collect::<Vec<_>>().join(" ")
}

fn num_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        let d = "[0-9\u{1040}-\u{1049}]";
        Regex::new(&format!(r"(?P<int>{d}{{1,3}}(?:,{d}{{3}})+|{d}+)(?:\.(?P<frac>{d}+))?")).unwrap()
    })
}

/// Replace `ဝ` (wa) by `၀` (zero) in digit runs: `(?:[၀-၉]|ဝ(?![ါ-ှ]))+` runs with a digit.
fn fix_wa(t: &[char]) -> String {
    let n = t.len();
    let token = |i: usize| {
        my_digit(t[i]) || (t[i] == '\u{101d}' && !(i + 1 < n && ('\u{102b}'..='\u{103e}').contains(&t[i + 1])))
    };
    let mut out = String::with_capacity(n * 3);
    let mut i = 0;
    while i < n {
        if token(i) {
            let mut j = i;
            while j < n && token(j) {
                j += 1;
            }
            let run = &t[i..j];
            let has_digit = run.iter().any(|&c| my_digit(c));
            out.extend(run.iter().map(|&c| if has_digit && c == '\u{101d}' { '\u{1040}' } else { c }));
            i = j;
        } else {
            out.push(t[i]);
            i += 1;
        }
    }
    out
}

const CURRENCIES: [&str; 9] = ["Ks", "KS", "ks", "MMK", "mmk", "Kyats", "Kyat", "kyats", "kyat"];

/// Length (code points) of `(?P<cur>\s?(?:Ks|…|kyats?)\b)` at `t[i..]`, if it matches.
fn currency_at(t: &[char], i: usize) -> Option<usize> {
    let try_at = |s: usize| -> Option<usize> {
        CURRENCIES.iter().find_map(|c| {
            let cc: Vec<char> = c.chars().collect();
            let e = s + cc.len();
            (e <= t.len() && t[s..e] == cc[..] && !(e < t.len() && py::is_word(t[e]))).then_some(e)
        })
    };
    if i < t.len() && py::is_space(t[i]) {
        if let Some(e) = try_at(i + 1) {
            return Some(e - i);
        }
    }
    try_at(i).map(|e| e - i)
}

pub fn verbalize(text: &str) -> String {
    if !text.chars().any(any_digit) {
        return text.to_string();
    }
    let t: Vec<char> = fix_wa(&text.chars().collect::<Vec<_>>()).chars().collect();
    let s: String = t.iter().collect();
    let idx = py::CharIndex::new(&s);
    let mut out = String::new();
    let mut pos = 0; // code points
    while let Some(m) = num_re().captures_at(&s, idx.byte(pos)) {
        let whole = m.get(0).unwrap();
        let (start, mut end) = (idx.cp(whole.start()), idx.cp(whole.end()));
        // (?P<k>[kK](?![A-Za-z]))?
        let k =
            end < t.len() && matches!(t[end], 'k' | 'K') && !(end + 1 < t.len() && t[end + 1].is_ascii_alphabetic());
        if k {
            end += 1;
        }
        // (?P<pct>\s?%)?
        let pct = if end < t.len() && t[end] == '%' {
            end += 1;
            true
        } else if end + 1 < t.len() && py::is_space(t[end]) && t[end + 1] == '%' {
            end += 2;
            true
        } else {
            false
        };
        let cur = currency_at(&t, end);
        if let Some(l) = cur {
            end += l;
        }

        let raw = to_ascii(&m["int"]).replace(',', "");
        let frac = m.name("frac").map(|f| f.as_str());
        let mut said = if (raw.len() > 1 && raw.starts_with('0') && frac.is_none()) || raw.len() > 10 {
            digit_by_digit(&raw)
        } else {
            let mut n: u64 = raw.parse().unwrap_or(0);
            if k {
                n *= 1000;
            }
            let mut w = number_words(n);
            if let Some(f) = frac {
                w += " \u{1012}\u{101e}\u{1019} "; // ဒသမ
                w += &digit_by_digit(&to_ascii(f));
            }
            w
        };
        if pct {
            said += " \u{101b}\u{102c}\u{1001}\u{102d}\u{102f}\u{1004}\u{103a}\u{1014}\u{103e}\u{102f}\u{1014}\u{103a}\u{1038}";
        }
        if cur.is_some() {
            said += " \u{1000}\u{103b}\u{1015}\u{103a}";
        }
        out.extend(&t[pos..start]);
        out.push(' ');
        out.push_str(&said);
        out.push(' ');
        pos = end;
        if pos >= t.len() {
            break;
        }
    }
    out.extend(&t[pos.min(t.len())..]);
    tidy(&out)
}

/// `re.sub('[ \t]{2,}', ' ')`, then drop a space before `!?.,။၊`, then strip.
pub(crate) fn tidy(s: &str) -> String {
    let c: Vec<char> = s.chars().collect();
    let mut collapsed: Vec<char> = Vec::with_capacity(c.len());
    let mut i = 0;
    while i < c.len() {
        if c[i] == ' ' || c[i] == '\t' {
            let mut j = i;
            while j < c.len() && (c[j] == ' ' || c[j] == '\t') {
                j += 1;
            }
            if j - i >= 2 {
                collapsed.push(' ');
            } else {
                collapsed.push(c[i]);
            }
            i = j;
        } else {
            collapsed.push(c[i]);
            i += 1;
        }
    }
    let mut out = String::with_capacity(s.len());
    for (i, &ch) in collapsed.iter().enumerate() {
        if ch == ' ' && collapsed.get(i + 1).is_some_and(|n| "!?.,\u{104b}\u{104a}".contains(*n)) {
            continue;
        }
        out.push(ch);
    }
    py::strip(&out).to_string()
}
