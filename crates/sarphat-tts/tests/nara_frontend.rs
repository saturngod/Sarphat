//! Parity with the Python Nara frontend (fixtures from rust/tools/gen_nara_fixtures.py).

use std::path::Path;

use sarphat_tts::nara::{
    frontend::{g2p, to_phonemes, verbalize, EnglishWords},
    split_speech,
};
use serde_json::Value;

fn check(path: &Path) -> usize {
    let cases: Vec<Value> = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let mut failures = Vec::new();
    for c in &cases {
        let text = c["text"].as_str().unwrap();
        let s = |k: &str| c[k].as_str().unwrap().to_string();
        let v = verbalize(text);
        let (phon, errors) = g2p::g2p(text, g2p::Lexicon::builtin());
        let pieces: Vec<String> = serde_json::from_value(c["pieces"].clone()).unwrap();
        let want_errors: Vec<String> = serde_json::from_value(c["errors"].clone()).unwrap();
        let checks = [
            ("verbalized", v.clone(), s("verbalized")),
            ("g2p", phon, s("g2p")),
            ("errors", format!("{errors:?}"), format!("{want_errors:?}")),
            ("pieces", format!("{:?}", split_speech(&v, 200)), format!("{pieces:?}")),
            ("spell", to_phonemes(&s("verbalized"), EnglishWords::Spell), s("spell")),
            ("skip", to_phonemes(&s("verbalized"), EnglishWords::Skip), s("skip")),
        ];
        for (what, got, want) in checks {
            if got != want {
                failures.push(format!("{what} for {text:?}:\n  got  {got:?}\n  want {want:?}"));
            }
        }
    }
    assert!(failures.is_empty(), "{} mismatches:\n{}", failures.len(), failures[..failures.len().min(15)].join("\n"));
    cases.len()
}

#[test]
fn frontend_matches_python() {
    let n = check(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/nara_frontend.json"));
    assert!(n > 100);
}

/// Thousands of paragraphs from local books (rust/tools/out, not committed).
#[test]
fn frontend_matches_python_on_local_books() {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/out/nara_books.json");
    if p.exists() {
        eprintln!("{} local cases", check(&p));
    }
}
