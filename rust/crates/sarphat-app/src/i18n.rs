//! UI strings: English source text, Burmese from the Qt Linguist file of the
//! Python app (`assets/i18n/sarphat_my.ts`), looked up by source text.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;

static BURMESE: AtomicBool = AtomicBool::new(false);

fn table() -> &'static HashMap<String, String> {
    static T: OnceLock<HashMap<String, String>> = OnceLock::new();
    T.get_or_init(|| {
        let raw = crate::assets::bytes("i18n/sarphat_my.ts").unwrap_or_default();
        parse_ts(&String::from_utf8_lossy(&raw))
    })
}

fn unescape(s: &str) -> String {
    s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&")
}

fn between<'a>(s: &'a str, open: &str, close: &str) -> Option<&'a str> {
    let a = s.find(open)? + open.len();
    let b = s[a..].find(close)? + a;
    Some(&s[a..b])
}

pub fn parse_ts(xml: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for msg in xml.split("<message>").skip(1) {
        let Some(src) = between(msg, "<source>", "</source>") else { continue };
        // <translation> or <translation type="...">
        let Some(start) = msg.find("<translation") else { continue };
        let rest = &msg[start..];
        let Some(gt) = rest.find('>') else { continue };
        if rest[..gt].ends_with('/') || rest[..gt].contains("unfinished") && !rest[gt + 1..].contains("</translation>")
        {
            continue;
        }
        let Some(end) = rest.find("</translation>") else { continue };
        let tr = &rest[gt + 1..end];
        if !tr.trim().is_empty() {
            map.insert(unescape(src), unescape(tr));
        }
    }
    map
}

/// "" = follow the OS, else "my" or "en".
pub fn set_language(setting: &str) {
    let my = match setting {
        "my" => true,
        "en" => false,
        _ => os_language().starts_with("my"),
    };
    BURMESE.store(my, Ordering::Relaxed);
}

pub fn is_burmese() -> bool {
    BURMESE.load(Ordering::Relaxed)
}

fn os_language() -> String {
    for k in ["LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Ok(v) = std::env::var(k) {
            if !v.is_empty() {
                return v.to_lowercase();
            }
        }
    }
    #[cfg(target_os = "macos")]
    if let Ok(out) = std::process::Command::new("defaults").args(["read", "-g", "AppleLanguages"]).output() {
        let s = String::from_utf8_lossy(&out.stdout).to_lowercase();
        if let Some(first) = s.split(['"', '\n', '(', ',']).map(str::trim).find(|x| !x.is_empty()) {
            return first.to_string();
        }
    }
    String::new()
}

/// Translate a UI string.
pub fn t(s: &str) -> String {
    if is_burmese() {
        if let Some(v) = table().get(s) {
            return v.clone();
        }
    }
    s.to_string()
}

/// Translate and fill `%1`, `%2`, ….
pub fn tf(s: &str, args: &[&str]) -> String {
    let mut out = t(s);
    for (i, a) in args.iter().enumerate().rev() {
        out = out.replace(&format!("%{}", i + 1), a);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_python_translations() {
        assert!(table().len() > 200, "{}", table().len());
        assert_eq!(table().get("Preparing audio…").map(String::as_str), Some("အသံ ပြင်ဆင်နေသည်…"));
        BURMESE.store(true, Ordering::Relaxed);
        assert_eq!(tf("%1/%2 chapters", &["3", "9"]), "အခန်း 3/9");
        BURMESE.store(false, Ordering::Relaxed);
        assert_eq!(tf("%1/%2 chapters", &["3", "9"]), "3/9 chapters");
    }
}
