//! Engine tests against installed models. They pass trivially (with a note)
//! where the model or runtime is not installed, as on CI.

use std::time::Duration;

use sarphat_core::{
    models::{download, HOWARD, NARA, NEUTTS},
    text::{make_segments, SplitOptions, WordBreaks},
};
use sarphat_tts::{
    audio, create_engine, engine::backend_available, CancelToken, EngineError, ModelKey, Priority, Voice, Worker,
};
use sha2::{Digest, Sha256};

const TEXT: &str = "မင်္ဂလာပါ။ ကျွန်တော့်နာမည် Ko Aung Aung ပါ၊ ၂၀၂၄ ခုနှစ်မှာ NLD အကြောင်း စာအုပ် ၃ အုပ် ဖတ်ခဲ့တယ်။";

/// SHA-256 of the 16-bit PCM that `python -m sarphat speak TEXT --voice shoon`
/// writes (Apple M1 Pro, onnxruntime 1.32, CPU). Float results can differ on
/// other CPUs, so this is a local check.
const PYTHON_PCM_SHA256: &str = "7f5bb7a8ec89362f0f0872a31041c448073c818995610388ebafabdf386265f7";

#[test]
fn nara_audio_matches_python() {
    if !download::is_installed(&NARA, "onnx", Some(&["shoon"])) {
        eprintln!("skipped: Nara voice shoon is not installed");
        return;
    }
    let mut e = create_engine(&ModelKey::new("nara-mini-v1")).unwrap();
    e.load(&mut |_| {}).unwrap();
    let p = NARA.segment_params();
    let opts = SplitOptions {
        max_characters: p.max_characters,
        target_characters: p.target_characters,
        words: WordBreaks::Icu,
    };
    let voice = Voice::preset("shoon", "Shoon");
    let pieces: Vec<(Vec<f32>, f64)> = make_segments(TEXT, opts, p.merge_below)
        .iter()
        .map(|s| (e.synthesize(&s.text, &voice, &CancelToken::new()).unwrap(), s.pause_after))
        .collect();
    let samples = audio::join(pieces.iter().map(|(a, p)| (a.as_slice(), *p)), 24000);
    assert_eq!(samples.len(), 163000);
    let pcm: Vec<u8> = samples.iter().flat_map(|&s| audio::to_pcm16(s).to_le_bytes()).collect();
    let digest: String = Sha256::digest(&pcm).iter().map(|b| format!("{b:02x}")).collect();
    if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        assert_eq!(digest, PYTHON_PCM_SHA256);
    }
}

#[test]
fn howard_gguf_cancel_and_recover() {
    if !backend_available("gguf").0 || !download::is_installed(&HOWARD, "gguf", None) {
        eprintln!("skipped: Howard GGUF or its runtime is not installed");
        return;
    }
    let worker = Worker::default();
    let mut key = ModelKey::new("howard-0.6b");
    key.backend = Some("gguf".into());
    worker.set_model(key).wait().unwrap();
    let voice = worker.info().voices.into_iter().find(|v| v.id == "female").expect("female voice");
    let long = "ဒီနေ့ ရာသီဥတု သာယာပါတယ်။ ".repeat(6);
    let t = worker.synthesize(&long, &voice, Priority::READER, None);
    std::thread::sleep(Duration::from_millis(800));
    t.cancel.cancel();
    assert_eq!(t.wait().unwrap_err(), EngineError::Cancelled);
    // The server answered the cancel (or was restarted): the next request works.
    let ok = worker.synthesize("ဟုတ်ကဲ့။", &voice, Priority::READER, None).wait().unwrap();
    assert!(ok.samples.len() > 2400 && ok.samples.iter().all(|s| s.is_finite()));
    assert_eq!(ok.sample_rate, 24000);
}

#[test]
fn howard_mlx_cancel_and_recover() {
    if !backend_available("mlx").0 || !download::is_installed(&HOWARD, "mlx", None) {
        eprintln!("skipped: Howard MLX or its runtime is not installed");
        return;
    }
    let worker = Worker::default();
    let mut key = ModelKey::new("howard-0.6b");
    key.backend = Some("mlx".into());
    worker.set_model(key).wait().unwrap();
    let voice = worker.info().voices.into_iter().next().expect("a Howard voice");
    let long = "ဒီနေ့ ရာသီဥတု သာယာပါတယ်။ ".repeat(6);
    let t = worker.synthesize(&long, &voice, Priority::READER, None);
    std::thread::sleep(Duration::from_millis(800));
    t.cancel.cancel();
    assert_eq!(t.wait().unwrap_err(), EngineError::Cancelled);
    let ok = worker.synthesize("ဟုတ်ကဲ့။", &voice, Priority::READER, None).wait().unwrap();
    assert!(ok.samples.len() > 2400 && ok.samples.iter().all(|s| s.is_finite()));
    assert_eq!(ok.sample_rate, 24000);
}

#[test]
fn neutts_speaks_cancels_and_recovers() {
    if !backend_available("neutts").0 || !download::is_installed(&NEUTTS, "neutts", None) {
        eprintln!("skipped: NeuTTS or its runtime is not installed");
        return;
    }
    let worker = Worker::default();
    worker.set_model(ModelKey::new("neutts-mini-1")).wait().unwrap();
    let voices = worker.info().voices;
    assert_eq!(voices.iter().map(|v| v.id.as_str()).collect::<Vec<_>>(), ["nora", "arthur"]);
    let speak = |text: &str, v: &Voice| worker.synthesize(text, v, Priority::READER, None).wait().unwrap();

    let long = "The old lighthouse keeper climbed the stairs slowly, counting every step as he went. ".repeat(3);
    let t = worker.synthesize(long.trim(), &voices[0], Priority::READER, None);
    std::thread::sleep(Duration::from_millis(150));
    t.cancel.cancel();
    assert_eq!(t.wait().unwrap_err(), EngineError::Cancelled);

    for v in &voices {
        let out = speak("It costs $5 on 3 May.", v);
        assert_eq!(out.sample_rate, 24000);
        assert!((24000..24000 * 8).contains(&out.samples.len()), "{} samples", out.samples.len());
        assert!(out.samples.iter().any(|s| s.abs() > 0.05));
    }
    // Burmese is skipped, not guessed at.
    assert!(speak("မင်္ဂလာပါ။", &voices[0]).samples.is_empty());
}
