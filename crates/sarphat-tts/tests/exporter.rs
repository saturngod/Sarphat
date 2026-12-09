//! Port of tests/test_export.py.

use std::{
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex, OnceLock,
    },
    time::{Duration, Instant},
};

use sarphat_core::{BookRecord, Library};
use sarphat_tts::{
    audio::join,
    exporter::{estimate, ExportJob, Exporter, JobStatus, Output, WhilePlaying},
    testing::{voice, FakeEngine},
    Worker,
};

fn home() -> &'static Path {
    static H: OnceLock<tempfile::TempDir> = OnceLock::new();
    H.get_or_init(|| {
        let d = tempfile::tempdir().unwrap();
        std::env::set_var("SARPHAT_HOME", d.path());
        d
    })
    .path()
}

fn epub3() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../sarphat-core/tests/fixtures/epub3.epub")
}

struct Setup {
    lib: Arc<Mutex<Library>>,
    rec: BookRecord,
    eng: FakeEngine,
    worker: Arc<Worker>,
    out: tempfile::TempDir,
}

fn setup() -> Setup {
    home();
    let dir = tempfile::tempdir().unwrap();
    let mut lib = Library::open(dir.path().join("library"));
    let rec = lib.import_book(&epub3(), false).unwrap();
    std::mem::forget(dir);
    let eng = FakeEngine::default();
    let worker = Arc::new(eng.worker());
    Setup { lib: Arc::new(Mutex::new(lib)), rec, eng, worker, out: tempfile::tempdir().unwrap() }
}

fn snapshot(j: &Arc<Mutex<ExportJob>>) -> ExportJob {
    j.lock().unwrap().clone()
}

#[test]
fn join_pauses() {
    let a = [1.0f32; 10];
    let out = join([(&a[..], 0.5), (&a[..], 1.0 / 6.0), (&a[..], 0.5)], 24);
    assert_eq!(out.len(), 10 + 12 + 10 + 4 + 10);
}

#[test]
fn export_per_chapter_resume_and_single() {
    let s = setup();
    let exp = Exporter::new(s.lib.clone(), s.worker.clone());
    let job = exp.enqueue(&s.rec.id, &[0, 1], s.out.path(), "nara-mini-v1", &voice(), Output::Both, 64, 0.5).unwrap();
    assert!(exp.wait(Some(Duration::from_secs(20))));
    let j = snapshot(&job);
    assert_eq!(j.status, JobStatus::Done, "{}", j.error);
    let folder = s.out.path().join(&s.rec.title);
    let mut files: Vec<String> = std::fs::read_dir(&folder)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".mp3"))
        .collect();
    files.sort();
    assert_eq!(files, ["01 - အခန်း ပထမ.mp3", "02 - Chapter Two.mp3", &format!("{}.mp3", s.rec.title)]);
    let combined = id3::Tag::read_from_path(folder.join(format!("{}.mp3", s.rec.title))).unwrap();
    let titles: Vec<String> = combined
        .chapters()
        .map(|c| c.frames.iter().find(|f| f.id() == "TIT2").and_then(|f| f.content().text()).unwrap().to_string())
        .collect();
    assert_eq!(titles, ["အခန်း ပထမ", "Chapter Two"]);
    assert_eq!(exp.chapter_status(&s.rec.id, 0), ("done", 1.0));

    let calls = s.eng.calls().len();
    let job2 =
        exp.enqueue(&s.rec.id, &[0, 1], s.out.path(), "nara-mini-v1", &voice(), Output::PerChapter, 64, 0.5).unwrap();
    assert!(exp.wait(Some(Duration::from_secs(20))));
    assert_eq!(snapshot(&job2).status, JobStatus::Done);
    assert_eq!(s.eng.calls().len(), calls, "finished chapters skipped");
}

#[test]
fn export_cancel_keeps_cache_for_resume() {
    let s = setup();
    s.eng.set_delay(50);
    let exp = Exporter::new(s.lib.clone(), s.worker.clone());
    let job =
        exp.enqueue(&s.rec.id, &[0], s.out.path(), "nara-mini-v1", &voice(), Output::PerChapter, 64, 0.5).unwrap();
    // Wait (not a fixed sleep: worker start-up is slow on Windows CI) until the
    // second segment has started, i.e. the first one is synthesized and cached.
    let deadline = Instant::now() + Duration::from_secs(10);
    while s.eng.calls().len() < 2 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    exp.cancel(None);
    exp.wait(Some(Duration::from_secs(5)));
    assert_eq!(snapshot(&job).status, JobStatus::Cancelled);
    let before = s.eng.calls();
    assert!(before.len() >= 2, "first segment never finished before cancel");
    s.eng.set_delay(0);
    let job2 =
        exp.enqueue(&s.rec.id, &[0], s.out.path(), "nara-mini-v1", &voice(), Output::PerChapter, 64, 0.5).unwrap();
    assert!(exp.wait(Some(Duration::from_secs(10))));
    assert_eq!(snapshot(&job2).status, JobStatus::Done);
    let resumed = &s.eng.calls()[before.len()..];
    assert!(!resumed.is_empty() && !resumed.contains(&before[0]), "cached segments not regenerated");
}

#[test]
fn export_waits_only_while_reader_plays() {
    let s = setup();
    let playing = Arc::new(AtomicBool::new(true));
    let p = playing.clone();
    let exp = Exporter::with_reader(
        s.lib.clone(),
        s.worker.clone(),
        Box::new(move || p.load(Ordering::SeqCst)),
        Box::new(|| WhilePlaying::Pause),
        None,
    );
    let seen = Arc::new(Mutex::new(Vec::new()));
    let sn = seen.clone();
    exp.on_change(move |j| sn.lock().unwrap().push(j.waiting_for_reader));
    let job =
        exp.enqueue(&s.rec.id, &[0], s.out.path(), "nara-mini-v1", &voice(), Output::PerChapter, 64, 0.5).unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while !snapshot(&job).waiting_for_reader && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    let j = snapshot(&job);
    assert!(j.waiting_for_reader && j.progress() == 0.0);
    assert!(s.eng.calls().is_empty());
    playing.store(false, Ordering::SeqCst);
    assert!(exp.wait(Some(Duration::from_secs(20))));
    let j = snapshot(&job);
    assert_eq!(j.status, JobStatus::Done, "{}", j.error);
    assert!(!j.waiting_for_reader && seen.lock().unwrap().contains(&true));
}

#[test]
fn estimate_numbers() {
    let s = setup();
    let e = estimate(&s.lib.lock().unwrap(), &s.rec.id, &[0, 1], "nara-mini-v1", None, 64);
    assert!(e.chapters == 2 && e.audio_seconds > 0.0 && e.bytes > 0);
}
