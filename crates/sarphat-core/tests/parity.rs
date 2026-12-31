//! Parity with the Python app: fixtures are generated from the Python code by
//! `rust/tools/gen_parity_fixtures.py` and must be reproduced exactly.

use std::path::{Path, PathBuf};

use sarphat_core::{
    epub::EpubBook,
    paths,
    text::{
        make_segments, normalize::zawgyi_probability, paragraphs_of, split, split_spans, zawgyi, SplitOptions,
        WordBreaks,
    },
    Bookmark, Library, Settings,
};
use serde_json::Value;

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

fn load(name: &str) -> Value {
    serde_json::from_str(&std::fs::read_to_string(fixtures().join(name)).unwrap()).unwrap()
}

fn syllable(max: usize, target: usize) -> SplitOptions {
    SplitOptions { max_characters: max, target_characters: target, words: WordBreaks::Syllable }
}

fn extraction(path: &Path) -> Value {
    let b = EpubBook::open(path).unwrap();
    serde_json::json!({
        "title": b.title, "author": b.author, "identifier": b.identifier, "language": b.language,
        "cover_path": b.cover_path, "opf_path": b.opf_path, "zawgyi_converted": b.zawgyi_converted,
        "chapters": b.chapters.iter().map(|c| serde_json::json!({
            "id": c.id, "title": c.title, "text": c.text, "files": c.files,
        })).collect::<Vec<_>>(),
    })
}

fn assert_same_extraction(epub: &Path, want: &Value) {
    let got = extraction(epub);
    for key in ["title", "author", "identifier", "language", "cover_path", "opf_path", "zawgyi_converted"] {
        assert_eq!(got[key], want[key], "{key} of {epub:?}");
    }
    let (g, w) = (got["chapters"].as_array().unwrap(), want["chapters"].as_array().unwrap());
    assert_eq!(g.len(), w.len(), "chapter count of {epub:?}");
    for (gc, wc) in g.iter().zip(w) {
        assert_eq!(gc["title"], wc["title"], "chapter {} title", wc["id"]);
        assert_eq!(gc["files"], wc["files"], "chapter {} files", wc["id"]);
        if gc["text"] != wc["text"] {
            let (gt, wt) = (gc["text"].as_str().unwrap(), wc["text"].as_str().unwrap());
            let at = gt.chars().zip(wt.chars()).take_while(|(a, b)| a == b).count();
            let ctx = |s: &str| s.chars().skip(at.saturating_sub(40)).take(80).collect::<String>();
            panic!("chapter {} text differs at char {at}:\n rust: {:?}\n  py:  {:?}", wc["id"], ctx(gt), ctx(wt));
        }
    }
}

#[test]
fn epub_extraction_matches_python() {
    for name in ["epub3", "epub2", "sample"] {
        assert_same_extraction(&fixtures().join(format!("{name}.epub")), &load(&format!("epub_{name}.json")));
    }
}

/// Books that cannot be committed: `gen_parity_fixtures.py --extra-epub` puts
/// them and their extraction JSON in rust/tools/out/. Skipped when absent.
#[test]
fn epub_extraction_matches_python_local_books() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/out");
    let Ok(entries) = std::fs::read_dir(&dir) else { return };
    for e in entries.flatten() {
        let p = e.path();
        if p.extension().is_some_and(|x| x == "epub") {
            let want: Value =
                serde_json::from_str(&std::fs::read_to_string(p.with_extension("json")).unwrap()).unwrap();
            assert_same_extraction(&p, &want);
            eprintln!("ok: {:?} ({} chapters)", p.file_name().unwrap(), want["chapters"].as_array().unwrap().len());
        }
    }
}

#[test]
fn epub_cover_and_errors() {
    let b = EpubBook::open(fixtures().join("epub3.epub")).unwrap();
    assert_eq!(b.cover_bytes().unwrap().1, "image/png");
    let dir = tempfile::tempdir().unwrap();
    let bad = dir.path().join("x.epub");
    std::fs::write(&bad, b"nope").unwrap();
    assert!(EpubBook::open(&bad).is_err());
}

#[test]
fn splitter_matches_python_syllable_mode() {
    let mut bad = Vec::new();
    for case in load("splitter_syllable.json").as_array().unwrap() {
        let text = case["text"].as_str().unwrap();
        let opts = syllable(case["max"].as_u64().unwrap() as usize, case["target"].as_u64().unwrap() as usize);
        let spans: Vec<Value> = split_spans(sarphat_core::py::strip(text), opts)
            .into_iter()
            .map(|(a, b)| serde_json::json!([a, b]))
            .collect();
        let pieces = split(text, opts);
        if Value::Array(spans) != case["spans"] || serde_json::json!(pieces) != case["split"] {
            bad.push(format!("max={} {text:?}\n rust: {pieces:?}\n  py:  {}", case["max"], case["split"]));
        }
    }
    assert!(bad.is_empty(), "{} mismatches:\n{}", bad.len(), bad.join("\n"));
}

#[test]
fn segments_match_python_syllable_mode() {
    for case in load("segments_syllable.json").as_array().unwrap() {
        let segs = make_segments(
            case["text"].as_str().unwrap(),
            syllable(140, 50),
            case["merge_below"].as_u64().unwrap() as usize,
        );
        let got: Vec<Value> = segs
            .iter()
            .map(|s| serde_json::json!([s.index, s.paragraph, s.text, s.char_start, s.char_end, s.pause_after]))
            .collect();
        assert_eq!(Value::Array(got), case["segments"]);
    }
}

#[test]
fn paragraphs_of_matches_python() {
    for case in load("paragraphs_of.json").as_array().unwrap() {
        assert_eq!(serde_json::json!(paragraphs_of(case["text"].as_str().unwrap())), case["paragraphs"]);
    }
}

#[test]
fn zawgyi_matches_myanmartools() {
    for case in load("zawgyi_raw.json").as_array().unwrap() {
        let t = case["text"].as_str().unwrap();
        let got = zawgyi::raw_probability(t);
        match case["p"].as_f64() {
            None => assert_eq!(got, f64::NEG_INFINITY, "{t:?}"),
            Some(want) => assert!((got - want).abs() <= 1e-12 * want.abs().max(1e-300), "{t:?}: {got} vs {want}"),
        }
    }
    for case in load("zawgyi.json").as_array().unwrap() {
        let t = case["text"].as_str().unwrap();
        let want = case["p"].as_f64().unwrap_or(f64::NEG_INFINITY);
        let got = zawgyi_probability(t);
        assert!(got == want || (got - want).abs() <= 1e-12 * want.abs(), "{t:?}: {got} vs {want}");
    }
    assert!(zawgyi_probability("ေနေကာင္းလား") > 0.95);
    assert!(zawgyi_probability("နေကောင်းလား") < 0.05);
}

/// The Swift golden file, with ICU4X word breaks (the default in the Rust app).
/// Lines that differ were reviewed by hand; see REVIEWED.
#[test]
fn splitter_vs_swift_golden_with_icu() {
    // 7: Swift also breaks the 66-char second sentence at its clause mark (၊); we keep
    //    it whole. Same reviewed difference as tests/test_splitter.py.
    const REVIEWED: &[usize] = &[7];
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let gold: Vec<Vec<String>> =
        serde_json::from_str(&std::fs::read_to_string(root.join("splitter_golden_swift.json")).unwrap()).unwrap();
    let corpus = std::fs::read_to_string(root.join("splitter_corpus.txt")).unwrap();
    let lines: Vec<&str> = corpus.split('\n').filter(|l| !l.is_empty()).collect();
    assert_eq!(gold.len(), lines.len());
    let opts = SplitOptions { words: WordBreaks::Icu, ..SplitOptions::default() };
    let mut diff = Vec::new();
    for (i, (line, g)) in lines.iter().zip(&gold).enumerate() {
        let got = split(line, opts);
        if &got != g && !REVIEWED.contains(&i) {
            diff.push(format!("line {i}:\n icu:   {got:?}\n swift: {g:?}"));
        }
    }
    assert!(diff.is_empty(), "{}", diff.join("\n"));
}

#[test]
fn splitter_invariants_both_modes() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let corpus = std::fs::read_to_string(root.join("splitter_corpus.txt")).unwrap();
    for words in [WordBreaks::Icu, WordBreaks::Syllable] {
        for limit in [60, 140, 200] {
            for line in corpus.split('\n').filter(|l| !l.is_empty()) {
                let opts = SplitOptions { max_characters: limit, target_characters: 50, words };
                let pieces = split(line, opts);
                assert!(pieces.iter().all(|p| p.chars().count() <= limit), "{words:?} {limit} {line}");
                assert_eq!(pieces.concat().replace(' ', ""), line.replace(' ', ""));
            }
        }
    }
}

#[test]
fn library_json_roundtrips_python_file_byte_for_byte() {
    let raw = std::fs::read_to_string(fixtures().join("library_py.json")).unwrap();
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("library.json"), &raw).unwrap();
    let lib = Library::open(dir.path());
    assert_eq!(lib.books.len(), 1);
    assert_eq!(lib.books[0].bookmarks[0].color, "yellow");
    lib.save().unwrap();
    assert_eq!(std::fs::read_to_string(dir.path().join("library.json")).unwrap(), raw);
}

#[test]
fn settings_json_roundtrips_python_file_byte_for_byte() {
    let raw = std::fs::read_to_string(fixtures().join("settings_py.json")).unwrap();
    let s = Settings::from_json(serde_json::from_str(&raw).unwrap());
    assert_eq!(s.speed, 1.25);
    assert_eq!(s.voice_for("nara-mini-v1"), "thazin");
    assert_eq!(String::from_utf8(paths::to_json_pretty(&s).unwrap()).unwrap(), raw);
}

#[test]
fn library_import_duplicate_reload_remove() {
    let dir = tempfile::tempdir().unwrap();
    let epub3 = fixtures().join("epub3.epub");
    let mut lib = Library::open(dir.path());
    let rec = lib.import_book(&epub3, false).unwrap();
    assert_eq!(rec.chapter_titles, ["အခန်း ပထမ", "Chapter Two"]);
    assert_eq!(lib.import_book(&epub3, false).unwrap().id, rec.id);
    lib.set_position(&rec.id, 1, 3, Some(0.5)).unwrap();
    lib.set_exported(&rec.id, 0, Some("/tmp/x.mp3")).unwrap();
    let mut mark = Bookmark::new(1, 2, "hi");
    mark.color = "yellow".into();
    lib.add_bookmark(&rec.id, mark).unwrap();

    let mut again = Library::open(dir.path());
    let r2 = again.record(&rec.id).unwrap();
    assert_eq!((r2.last_chapter, r2.last_segment, r2.last_scroll), (1, 3, 0.5));
    assert_eq!(r2.exported.get("0").map(String::as_str), Some("/tmp/x.mp3"));
    assert_eq!(r2.bookmarks[0].color, "yellow");
    assert!(r2.progress() > 0.0 && r2.progress() < 1.0);
    assert_eq!(again.book(&rec.id).unwrap().chapters[1].title, "Chapter Two");
    again.remove(&rec.id).unwrap();
    assert!(Library::open(dir.path()).books.is_empty());
    assert!(!again.file_path(&rec.id).exists());
}

#[test]
fn noted_position_reaches_disk_on_flush_or_the_next_save() {
    let dir = tempfile::tempdir().unwrap();
    let mut lib = Library::open(dir.path());
    let id = lib.import_book(&fixtures().join("epub3.epub"), false).unwrap().id;
    let on_disk = || {
        let lib = Library::open(dir.path());
        let r = lib.record(&id).unwrap();
        (r.last_chapter, r.last_segment)
    };
    lib.note_position(&id, 1, 4);
    assert_eq!(lib.record(&id).unwrap().last_segment, 4);
    assert_eq!(on_disk(), (0, 0));
    lib.flush().unwrap();
    assert_eq!(on_disk(), (1, 4));
    // Setting the position that was only noted still saves it.
    lib.note_position(&id, 1, 5);
    lib.set_position(&id, 1, 5, None).unwrap();
    assert_eq!(on_disk(), (1, 5));
}
