//! WSOLA parity with the Python player (`audiotsm.wsola`); fixtures from `tests/fixtures/wsola`.

use sarphat_tts::audio::{npy, time_stretch};
use std::path::PathBuf;

fn fixture(name: &str) -> Vec<f32> {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/wsola").join(name);
    npy::load(&p).unwrap()
}

#[test]
fn wsola_matches_audiotsm() {
    let x = fixture("input.npy");
    for rate in ["0.5", "0.75", "1.25", "1.5", "2.0", "3.0"] {
        let want = fixture(&format!("rate_{rate}.npy"));
        let got = time_stretch(&x, rate.parse().unwrap());
        assert_eq!(got.len(), want.len(), "rate {rate}");
        let worst = got.iter().zip(&want).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max);
        assert!(worst < 1e-5, "rate {rate}: max difference {worst}");
    }
}
