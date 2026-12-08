//! Regex-based XML scanning and HTML → paragraphs, the same rules as the
//! Python and Swift apps (not a real parser, on purpose: the output must match).

use std::{collections::HashMap, sync::OnceLock};

use regex::Regex;

use crate::py;

macro_rules! re {
    ($name:ident, $pat:expr) => {
        fn $name() -> &'static Regex {
            static R: OnceLock<Regex> = OnceLock::new();
            R.get_or_init(|| Regex::new($pat).expect("regex"))
        }
    };
}

re!(attr_re, r#"([A-Za-z_:][A-Za-z0-9_:.-]*)\s*=\s*(?:"([^"]*)"|'([^']*)')"#);
re!(tag_re, r"<[^>]+>");
re!(body_re, r"(?i)<body[^>]*>([\s\S]*)</body>");
re!(drop_open_re, r"(?i)<(script|style|head|svg)");
re!(comment_re, r"<!--[\s\S]*?-->");
re!(src_ws_re, r"[\r\n\t]+");
re!(br_re, r"(?i)<br\s*/?>");
re!(
    block_re,
    r"(?i)</?(?:p|div|h[1-6]|li|tr|blockquote|section|article|header|footer|aside|figure|figcaption|pre|dd|dt|table|ul|ol|hr|title)(?:\s[^>]*)?/?>"
);
re!(spaces_re, "[ \u{a0}\u{200b}]+");
re!(heading_re, r"(?i)<h[1-3][^>]*>([\s\S]*?)</h[1-3]>");
re!(ws_re, r"\s+");

pub struct XmlScan;

impl XmlScan {
    /// Attributes of every `<tag …>` (any namespace prefix), names without prefix.
    pub fn attributes(tag: &str, xml: &str) -> Vec<HashMap<String, String>> {
        let r = Regex::new(&format!(r"<(?:[A-Za-z0-9_-]+:)?{}(\s[^>]*)?/?>", regex::escape(tag))).expect("regex");
        r.captures_iter(xml).map(|c| Self::parse_attributes(c.get(1).map_or("", |m| m.as_str()))).collect()
    }

    /// Stripped text content of every `<tag>…</tag>`.
    pub fn text(tag: &str, xml: &str) -> Vec<String> {
        let t = regex::escape(tag);
        let r = Regex::new(&format!(r"<(?:[A-Za-z0-9_-]+:)?{t}(?:\s[^>]*)?>([\s\S]*?)</(?:[A-Za-z0-9_-]+:)?{t}>"))
            .expect("regex");
        r.captures_iter(xml).map(|c| py::strip(&strip_tags(&c[1])).to_string()).collect()
    }

    pub fn parse_attributes(text: &str) -> HashMap<String, String> {
        let mut out = HashMap::new();
        for c in attr_re().captures_iter(text) {
            let mut name = &c[1];
            if let Some(i) = name.rfind(':') {
                name = &name[i + 1..];
            }
            let v = c.get(2).or(c.get(3)).map_or("", |m| m.as_str());
            out.insert(name.to_string(), v.to_string());
        }
        out
    }
}

pub fn strip_tags(s: &str) -> String {
    tag_re().replace_all(s, "").into_owned()
}

/// `re.sub(r"<(script|style|head|svg)[\s\S]*?</\1>", " ", s, flags=re.I)`.
/// Rust's regex has no backreferences, so the closing tag is searched by hand,
/// case-insensitively, as Python's backreference matches under re.I.
fn drop_blocks(s: &str) -> String {
    let lower = s.to_lowercase();
    // to_lowercase can change byte lengths for some scripts; fall back to ASCII-only lowering then.
    let ascii_lower;
    let hay = if lower.len() == s.len() {
        &lower
    } else {
        ascii_lower = s.to_ascii_lowercase();
        &ascii_lower
    };
    let mut out = String::with_capacity(s.len());
    let mut pos = 0; // start of text not yet copied
    let mut search = 0;
    while let Some(m) = drop_open_re().captures_at(s, search) {
        let whole = m.get(0).unwrap();
        let close = format!("</{}>", m[1].to_lowercase());
        if let Some(rel) = hay[whole.end()..].find(&close) {
            let end = whole.end() + rel + close.len();
            out.push_str(&s[pos..whole.start()]);
            out.push(' ');
            pos = end;
            search = end;
        } else {
            // No closing tag: this start fails; try from the next character.
            search = whole.start() + s[whole.start()..].chars().next().map_or(1, char::len_utf8);
        }
    }
    out.push_str(&s[pos..]);
    out
}

/// Body text as trimmed, non-empty paragraphs.
pub fn paragraphs_from_html(html: &str) -> Vec<String> {
    let mut s: String = match body_re().find(html) {
        Some(m) => m.as_str().to_string(),
        None => html.to_string(),
    };
    s = drop_blocks(&s);
    s = comment_re().replace_all(&s, " ").into_owned();
    s = src_ws_re().replace_all(&s, " ").into_owned();
    s = br_re().replace_all(&s, "\n").into_owned();
    s = block_re().replace_all(&s, "\n").into_owned();
    s = strip_tags(&s);
    s = decode_entities(&s);
    s.split('\n')
        .map(|line| py::strip(&spaces_re().replace_all(line, " ")).to_string())
        .filter(|l| !l.is_empty())
        .collect()
}

pub fn first_heading(html: &str) -> Option<String> {
    let c = heading_re().captures(html)?;
    let text = ws_re().replace_all(&decode_entities(&strip_tags(&c[1])), " ").into_owned();
    let text = py::strip(&text).to_string();
    (!text.is_empty()).then_some(text)
}

fn named(name: &str) -> Option<&'static str> {
    Some(match name {
        "amp" => "&",
        "lt" => "<",
        "gt" => ">",
        "quot" => "\"",
        "apos" => "'",
        "nbsp" => "\u{a0}",
        "mdash" => "—",
        "ndash" => "–",
        "hellip" => "…",
        "lsquo" => "‘",
        "rsquo" => "’",
        "ldquo" => "“",
        "rdquo" => "”",
        "laquo" => "«",
        "raquo" => "»",
        "copy" => "©",
        "reg" => "®",
        "trade" => "™",
        "shy" => "",
        "zwnj" => "\u{200c}",
        "zwj" => "\u{200d}",
        "bull" => "•",
        "middot" => "·",
        "deg" => "°",
        "times" => "×",
        _ => return None,
    })
}

/// Python `int(s, base)` for the plain digit strings found in entities.
fn parse_int(s: &str, radix: u32) -> Option<u32> {
    let s = py::strip(s).replace('_', "");
    let s = s.strip_prefix('+').unwrap_or(&s);
    if s.is_empty() {
        return None;
    }
    u32::from_str_radix(s, radix).ok()
}

pub fn decode_entities(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let c: Vec<char> = s.chars().collect();
    let n = c.len();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    loop {
        let Some(amp) = (i..n).find(|&k| c[k] == '&') else {
            out.extend(&c[i..]);
            break;
        };
        out.extend(&c[i..amp]);
        let after = amp + 1;
        // s.find(";", after, after + 10)
        let semi = (after..(after + 10).min(n)).find(|&k| c[k] == ';');
        let mut repl: Option<String> = None;
        if let Some(semi) = semi {
            let name: String = c[after..semi].iter().collect();
            repl = if name.starts_with("#x") || name.starts_with("#X") {
                parse_int(&name[2..], 16).and_then(char::from_u32).map(String::from)
            } else if let Some(d) = name.strip_prefix('#') {
                parse_int(d, 10).and_then(char::from_u32).map(String::from)
            } else {
                named(&name).map(str::to_string)
            };
        }
        match (repl, semi) {
            (Some(r), Some(semi)) => {
                out.push_str(&r);
                i = semi + 1;
            }
            _ => {
                out.push('&');
                i = after;
            }
        }
        if i >= n {
            break;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn python_helpers() {
        assert_eq!(decode_entities("&amp;&#x1000;&#4096;&bogus;&"), "&ကက&bogus;&");
        assert_eq!(
            paragraphs_from_html("<html><head><title>T</title></head><body><p>a\n b</p><li>c</li></body></html>"),
            ["a b", "c"]
        );
        assert_eq!(drop_blocks("a<SCRIPT>x</script>b<style>y"), "a b<style>y");
        assert_eq!(drop_blocks("<header>h</header><p>t</p></head>z"), " z");
    }
}
