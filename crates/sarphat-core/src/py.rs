//! Python `str` semantics that the ported code depends on.
//!
//! Offsets throughout the core are **code-point indices** (as in Python), not
//! UTF-8 byte offsets, because they are stored (bookmarks, positions) and
//! shared with the UI. [`CharIndex`] converts between the two.

/// `str.isspace()` for one character: Unicode White_Space plus the ASCII
/// information separators U+001C–U+001F, which Python also counts.
pub fn is_space(c: char) -> bool {
    c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c)
}

/// Python `re` `\w` (str patterns): `str.isalnum()` or `_`, i.e. letters and
/// numbers by general category. Unlike Rust's `\w` it excludes combining marks
/// (Burmese vowel signs), which matters for `\b`.
pub fn is_word(c: char) -> bool {
    use unicode_properties::{GeneralCategoryGroup as G, UnicodeGeneralCategory};
    c == '_' || matches!(c.general_category_group(), G::Letter | G::Number)
}

/// Python `re` `\d` (str patterns): Unicode decimal digits (Nd).
pub fn is_decimal(c: char) -> bool {
    use unicode_properties::{GeneralCategory, UnicodeGeneralCategory};
    c.general_category() == GeneralCategory::DecimalNumber
}

/// `str.split()` with no separator.
pub fn split(s: &str) -> impl Iterator<Item = &str> {
    s.split(is_space).filter(|t| !t.is_empty())
}

/// `str.strip()`.
pub fn strip(s: &str) -> &str {
    s.trim_matches(is_space)
}

pub fn rstrip(s: &str) -> &str {
    s.trim_end_matches(is_space)
}

pub fn lstrip(s: &str) -> &str {
    s.trim_start_matches(is_space)
}

/// `str.splitlines()` (without keepends).
pub fn splitlines(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut it = s.char_indices().peekable();
    while let Some((i, c)) = it.next() {
        let brk = matches!(
            c,
            '\n' | '\r' | '\u{0b}' | '\u{0c}' | '\u{1c}' | '\u{1d}' | '\u{1e}' | '\u{85}' | '\u{2028}' | '\u{2029}'
        );
        if brk {
            out.push(&s[start..i]);
            let mut end = i + c.len_utf8();
            if c == '\r' {
                if let Some(&(j, '\n')) = it.peek() {
                    it.next();
                    end = j + 1;
                }
            }
            start = end;
        }
    }
    if start < s.len() {
        out.push(&s[start..]);
    }
    out
}

/// Number of code points (`len(s)`).
pub fn len(s: &str) -> usize {
    s.chars().count()
}

/// Code-point slice `s[a:b]` (clamped like Python).
pub fn slice(s: &str, a: usize, b: usize) -> &str {
    let idx = CharIndex::new(s);
    let (a, b) = (a.min(idx.len()), b.min(idx.len()));
    if a >= b {
        return "";
    }
    &s[idx.byte(a)..idx.byte(b)]
}

/// Maps code-point indices to byte offsets and back for one string.
pub struct CharIndex {
    /// Byte offset of each code point, plus the total length at the end.
    bytes: Vec<usize>,
}

impl CharIndex {
    pub fn new(s: &str) -> Self {
        let mut bytes: Vec<usize> = s.char_indices().map(|(b, _)| b).collect();
        bytes.push(s.len());
        Self { bytes }
    }

    /// Number of code points.
    pub fn len(&self) -> usize {
        self.bytes.len() - 1
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Byte offset of code point `cp` (`cp == len` gives the string length).
    pub fn byte(&self, cp: usize) -> usize {
        self.bytes[cp]
    }

    /// Code-point index of a byte offset that lies on a char boundary.
    pub fn cp(&self, byte: usize) -> usize {
        self.bytes.binary_search(&byte).unwrap_or_else(|i| i)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splitlines_matches_python() {
        assert_eq!(splitlines("a\r\nb\rc\n"), ["a", "b", "c"]);
        assert_eq!(splitlines("a\u{85}b\u{2028}c"), ["a", "b", "c"]);
        assert_eq!(splitlines(""), Vec::<&str>::new());
        assert_eq!(splitlines("\n\nx"), ["", "", "x"]);
    }

    #[test]
    fn char_index_roundtrip() {
        let s = "aမ်b";
        let ix = CharIndex::new(s);
        assert_eq!(ix.len(), 4);
        assert_eq!(slice(s, 1, 3), "မ်");
        assert_eq!(ix.cp(ix.byte(3)), 3);
    }
}
