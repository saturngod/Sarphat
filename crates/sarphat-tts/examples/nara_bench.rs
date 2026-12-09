//! Time Nara load and synthesis: `cargo run --release --example nara_bench -- "<text>" [voice]`.
use std::time::Instant;

use sarphat_tts::{create_engine, CancelToken, ModelKey, Voice};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let text = args.get(1).cloned().unwrap_or_else(|| "မင်္ဂလာပါ။".into());
    let voice = Voice::preset(args.get(2).map_or("shoon", |s| s.as_str()), "");
    let mut e = create_engine(&ModelKey::new("nara-mini-v1")).unwrap();
    e.load(&mut |_| {}).unwrap();
    for round in 0..3 {
        let t = Instant::now();
        let a = e.synthesize(&text, &voice, &CancelToken::new()).unwrap();
        let s = t.elapsed().as_secs_f64();
        println!(
            "round {round}: {:.2}s for {:.2}s audio (RTF {:.3})",
            s,
            a.len() as f64 / 24000.0,
            s / (a.len() as f64 / 24000.0)
        );
    }
}
