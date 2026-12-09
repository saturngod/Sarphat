//! A deterministic engine for tests (port of `tests/fakes.py`): 0.05 s of
//! audio per character, optional delay, optional failure.

use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use sarphat_core::models::{ModelSpec, NARA};

use crate::engine::{CancelToken, Engine, EngineError, Result, Voice};

#[derive(Clone, Default)]
pub struct FakeEngine {
    pub calls: Arc<Mutex<Vec<String>>>,
    pub delay: Arc<Mutex<Duration>>,
    pub fail_on: Option<String>,
}

impl FakeEngine {
    pub fn with_delay(ms: u64) -> Self {
        let e = Self::default();
        *e.delay.lock().unwrap() = Duration::from_millis(ms);
        e
    }
    pub fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }
    pub fn set_delay(&self, ms: u64) {
        *self.delay.lock().unwrap() = Duration::from_millis(ms);
    }
    /// A worker whose engine is this one, with the model already selected.
    pub fn worker(&self) -> crate::Worker {
        let e = self.clone();
        let w = crate::Worker::new(Box::new(move |_| Ok(Box::new(e.clone()) as Box<dyn Engine>)));
        w.set_model(crate::ModelKey::new("nara-mini-v1")).wait().expect("fake load");
        w
    }
}

pub fn voice() -> Voice {
    Voice::preset("v1", "Voice 1")
}

impl Engine for FakeEngine {
    fn spec(&self) -> &'static ModelSpec {
        &NARA
    }
    fn backend(&self) -> &'static str {
        "fake"
    }
    fn load(&mut self, progress: &mut dyn FnMut(&str)) -> Result<()> {
        progress("fake ready");
        Ok(())
    }
    fn voices(&self) -> Vec<Voice> {
        vec![voice()]
    }
    fn synthesize(&mut self, text: &str, _voice: &Voice, cancel: &CancelToken) -> Result<Vec<f32>> {
        self.calls.lock().unwrap().push(text.to_string());
        let delay = *self.delay.lock().unwrap();
        let end = Instant::now() + delay;
        while Instant::now() < end {
            cancel.check()?;
            std::thread::sleep(Duration::from_millis(2));
        }
        if self.fail_on.as_deref().is_some_and(|f| text.contains(f)) {
            return Err(EngineError::failed("boom"));
        }
        let n = (text.chars().count() as f64 * 0.05 * 24000.0) as usize;
        Ok((0..n).map(|i| 0.1 * (i as f32 / 10.0).sin()).collect())
    }
    fn close(&mut self) {}
}
