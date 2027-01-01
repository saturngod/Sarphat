//! Reader state machine with the fake engine (port of tests/test_worker_reader.py).

use sarphat_tts::audio::{Output, SegmentPlayer};
use sarphat_tts::reader::{Change, ReaderModel, SegmentState};
use sarphat_tts::testing::{voice, FakeEngine};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Poll until `cond` holds (events arrive on other threads); false after 5 s.
fn eventually(cond: impl Fn() -> bool) -> bool {
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if cond() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    cond()
}

fn reader(engine: FakeEngine) -> (ReaderModel, Arc<SegmentPlayer>) {
    let player = Arc::new(SegmentPlayer::new(24000, Output::None));
    let r = ReaderModel::new(Arc::new(engine.worker()), player.clone());
    r.set_voice_only(voice());
    (r, player)
}

#[test]
fn generates_ahead_and_plays_to_end() {
    let (r, p) = reader(FakeEngine::with_delay(10));
    let ended = Arc::new(AtomicBool::new(false));
    let e = ended.clone();
    r.on_reached_end(move || e.store(true, Ordering::SeqCst));
    let changes = Arc::new(Mutex::new(Vec::new()));
    let c = changes.clone();
    r.on_change(move |w| c.lock().unwrap().push(w));
    r.open("မင်္ဂလာပါ။ နေကောင်းလား။\nနောက်တစ်ပိုဒ်။", "doc", None).unwrap();
    assert!(r.segment_count() >= 2);
    r.start_reading(0);
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline && !ended.load(Ordering::SeqCst) {
        p.pull(24000); // drain one second per step, faster than real time
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(ended.load(Ordering::SeqCst));
    assert!(r.segment_states().iter().all(|s| *s == SegmentState::Ready));
    assert!(r.audio_for_export().is_some());
    let rtf = r.real_time_factor();
    assert!(0.0 < rtf && rtf < 1.0, "rtf {rtf}");
    let changes = changes.lock().unwrap();
    assert!(changes.contains(&Change::Segments) && changes.contains(&Change::Playing));
}

#[test]
fn regenerates_on_voice_change() {
    let (r, _p) = reader(FakeEngine::default());
    let dir = tempfile::tempdir().unwrap();
    r.open("တစ်။ နှစ်။", "doc", None).unwrap();
    r.start_reading(0);
    assert!(eventually(|| !r.is_generating()));
    let wav = dir.path().join("a.wav");
    r.export_wav(&wav).unwrap();
    assert!(std::fs::metadata(&wav).unwrap().len() > 1000);
    r.set_voice("nara-mini-v1", voice()).unwrap();
    assert!(r.segment_states()[0] != SegmentState::Ready || r.is_generating());
}

#[test]
fn buffers_until_enough_lead_then_plays_and_skips() {
    let (r, p) = reader(FakeEngine::with_delay(30));
    r.open("တစ်။ နှစ်။ သုံး။ လေး။ ငါး။\nခြောက်။", "doc", None).unwrap();
    r.start_reading(0);
    // Nothing is ready yet: the reader waits for audio before playing.
    assert!(r.is_buffering() || !p.is_active());
    assert!(eventually(|| !r.is_generating()));
    assert!(!r.is_buffering());
    assert!(p.is_active());
    assert!(eventually(|| r.playing_index() == Some(0)));
    r.next();
    assert!(eventually(|| r.playing_index() == Some(1)));
    assert_eq!(p.queued_indices().first(), Some(&1));
    r.previous();
    assert!(eventually(|| r.playing_index() == Some(0)));
    r.toggle_pause();
    assert!(r.is_paused());
    r.toggle_pause();
    assert!(r.is_playing());
    r.stop_all();
    assert!(!p.is_active());
    assert!(r.time_left(Some(0)) > 0.0);
}

#[test]
fn elapsed_total_follows_the_playing_segment() {
    let (r, p) = reader(FakeEngine::default());
    assert_eq!(r.elapsed_total(), (0.0, 0.0));
    r.open("မင်္ဂလာပါ။ နေကောင်းလား။\nနောက်တစ်ပိုဒ်။", "doc", None).unwrap();
    r.start_reading(0);
    assert!(eventually(|| !r.is_generating() && p.is_active()));
    let segs = r.segments();
    assert!(segs.len() >= 2, "{} segments", segs.len());
    let total: f64 = segs.iter().map(|s| s.seconds + s.seg.pause_after).sum();
    assert!((r.elapsed_total().1 - total).abs() < 1e-9);
    r.start_reading(1);
    p.pull(240);
    let want = segs[0].seconds + segs[0].seg.pause_after + 0.01;
    assert!((r.elapsed_total().0 - want).abs() < 1e-9);
}
