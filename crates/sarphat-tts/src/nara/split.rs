//! Nara's own splitter for over-long text (`split_speech` in `nara_onnx.py`).

use sarphat_core::py;

/// `re.split(r"(?<=[marks])\s*", text)`: cut after each mark, eating following
/// whitespace. (Python also yields empty pieces, which callers drop anyway.)
fn split_after(text: &str, marks: &[char]) -> Vec<String> {
    let c: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut i = 0;
    while i < c.len() {
        cur.push(c[i]);
        if marks.contains(&c[i]) {
            out.push(std::mem::take(&mut cur));
            i += 1;
            while i < c.len() && py::is_space(c[i]) {
                i += 1;
            }
            continue;
        }
        i += 1;
    }
    out.push(cur);
    out
}

pub fn split_speech(text: &str, limit: usize) -> Vec<String> {
    let mut units: Vec<String> = Vec::new();
    for sentence in split_after(text, &['\u{104b}', '!', '?', '…', '\n']) {
        for clause in split_after(&sentence, &['\u{104a}']) {
            let mut clause = clause;
            while py::len(&clause) > limit {
                let c: Vec<char> = clause.chars().collect();
                let cut = c[..limit].iter().rposition(|&x| x == ' ').filter(|&p| p > 0).unwrap_or(limit);
                units.push(c[..cut].iter().collect());
                clause = py::strip(&c[cut..].iter().collect::<String>()).to_string();
            }
            let s = py::strip(&clause);
            if !s.is_empty() {
                units.push(s.to_string());
            }
        }
    }
    let mut pieces = Vec::new();
    let mut current = String::new();
    for unit in units {
        if !current.is_empty() && py::len(&current) + 1 + py::len(&unit) > limit {
            pieces.push(std::mem::replace(&mut current, unit));
        } else {
            current = py::strip(&format!("{current} {unit}")).to_string();
        }
    }
    if !current.is_empty() {
        pieces.push(current);
    }
    pieces
}
