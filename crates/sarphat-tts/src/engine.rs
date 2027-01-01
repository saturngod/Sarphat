//! The engine interface shared by every model/backend, voices, cancellation,
//! backend selection and `create_engine` (port of `sarphat/tts/base.py`).

use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
};

use sarphat_core::{
    models::{self, download, ModelSpec},
    paths,
};

use crate::{
    howard::HowardGgufEngine, howard_mlx::HowardMlxEngine, nara::frontend::EnglishWords, nara::NaraEngine,
    neutts::NeuttsEngine,
};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EngineError {
    #[error("cancelled")]
    Cancelled,
    #[error("{0}")]
    Failed(String),
}

impl EngineError {
    pub fn failed(msg: impl std::fmt::Display) -> Self {
        Self::Failed(msg.to_string())
    }
}

pub type Result<T, E = EngineError> = std::result::Result<T, E>;

/// A cancel flag shared between the requester and the worker.
#[derive(Debug, Clone, Default)]
pub struct CancelToken(Arc<AtomicBool>);

impl CancelToken {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
    pub fn check(&self) -> Result<()> {
        if self.is_cancelled() {
            Err(EngineError::Cancelled)
        } else {
            Ok(())
        }
    }
    pub fn flag(&self) -> &AtomicBool {
        &self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VoiceKind {
    Preset,
    Reference,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Voice {
    pub id: String,
    pub name: String,
    pub kind: VoiceKind,
    /// Reference clip (clone models).
    pub ref_audio: Option<PathBuf>,
}

impl Voice {
    pub fn preset(id: &str, name: &str) -> Self {
        Self { id: id.into(), name: name.into(), kind: VoiceKind::Preset, ref_audio: None }
    }
}

pub trait Engine: Send {
    fn spec(&self) -> &'static ModelSpec;
    fn backend(&self) -> &'static str;
    fn sample_rate(&self) -> u32 {
        self.spec().sample_rate
    }
    fn load(&mut self, progress: &mut dyn FnMut(&str)) -> Result<()>;
    fn voices(&self) -> Vec<Voice>;
    /// Mono f32 samples at `sample_rate`.
    fn synthesize(&mut self, text: &str, voice: &Voice, cancel: &CancelToken) -> Result<Vec<f32>>;
    fn close(&mut self);
}

/// User-added reference clips for clone models: `<data>/voices/<model>/<id>.wav`
/// with an optional `<id>.name` holding the display name.
pub fn user_voices(model_id: &str) -> Vec<Voice> {
    let folder = paths::voices_dir().join(model_id);
    let Ok(rd) = std::fs::read_dir(&folder) else { return vec![] };
    let mut wavs: Vec<PathBuf> =
        rd.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "wav")).collect();
    wavs.sort();
    wavs.into_iter()
        .map(|wav| {
            let stem = wav.file_stem().unwrap_or_default().to_string_lossy().into_owned();
            let name = std::fs::read_to_string(wav.with_extension("name"))
                .map(|s| s.trim().to_string())
                .unwrap_or_else(|_| stem.clone());
            Voice { id: format!("user:{stem}"), name, kind: VoiceKind::Reference, ref_audio: Some(wav) }
        })
        .collect()
}

const APPLE_SILICON: bool = cfg!(all(target_os = "macos", target_arch = "aarch64"));

/// Whether a backend is offered on this platform. Howard has one engine per platform:
/// MLX (inside the app) on Apple silicon, GGUF on Windows, Linux and Intel Macs.
pub fn backend_supported_here(backend: &str) -> bool {
    match backend {
        "mlx" => APPLE_SILICON,
        "gguf" => !APPLE_SILICON,
        _ => true,
    }
}

/// Installed backends this platform can use (an old GGUF download on an Apple
/// silicon Mac does not count).
pub fn usable_installed_backends(spec: &ModelSpec) -> Vec<&'static str> {
    download::installed_backends(spec).into_iter().filter(|b| backend_supported_here(b)).collect()
}

/// Whether a backend can run in this build on this machine, and why not.
pub fn backend_available(backend: &str) -> (bool, String) {
    match backend {
        "onnx" => (true, String::new()),
        "gguf" if APPLE_SILICON => (false, "On this Mac, Howard runs on MLX.".into()),
        "gguf" => {
            let ok = crate::howard::find_server().is_some() || crate::howard::find_binary().is_some();
            (
                ok,
                if ok {
                    String::new()
                } else {
                    "The qwen-tts runtime is not installed (scripts/build_qwentts.sh).".into()
                },
            )
        }
        "mlx" => {
            if !APPLE_SILICON {
                (false, "MLX needs a Mac with Apple silicon.".into())
            } else if crate::howard_mlx::available() {
                (true, String::new())
            } else {
                (false, "This copy of Sarphat is missing MLX's GPU files (mlx.metallib).".into())
            }
        }
        "neutts" => match crate::neutts::library() {
            Ok(_) => (true, String::new()),
            Err(why) => (false, why),
        },
        other => (false, format!("Unknown backend {other}")),
    }
}

/// The backend to use: Howard on MLX on Apple silicon and GGUF elsewhere, onnx for Nara,
/// NeuTTS on its own runtime; installed backends first; `SARPHAT_BACKEND` overrides among
/// those this platform offers.
pub fn best_backend(spec: &ModelSpec) -> Option<&'static str> {
    if let Ok(forced) = std::env::var("SARPHAT_BACKEND") {
        if let Some(b) = spec.backend_names().find(|b| *b == forced && backend_supported_here(b)) {
            return Some(b);
        }
    }
    let candidates: Vec<&'static str> = ["gguf", "mlx", "onnx", "neutts"]
        .into_iter()
        .filter_map(|b| spec.backend_names().find(|x| *x == b))
        .filter(|b| backend_available(b).0)
        .collect();
    candidates.iter().copied().find(|b| download::is_installed(spec, b, None)).or(candidates.first().copied())
}

/// What to load: model, backend (None = best) and engine options.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct EngineOptions {
    /// Nara: how English words are read.
    pub english_words: EnglishWords,
    /// Howard GGUF quantization ("Q8_0" or "Q4_K_M"); falls back to an installed one.
    pub quant: Option<String>,
    pub seed: Option<i64>,
    /// ONNX intra-op threads (default: min(4, cores)).
    pub threads: Option<usize>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ModelKey {
    pub model_id: String,
    pub backend: Option<String>,
    pub options: EngineOptions,
}

impl ModelKey {
    pub fn new(model_id: &str) -> Self {
        Self { model_id: model_id.into(), backend: None, options: EngineOptions::default() }
    }
}

pub fn create_engine(key: &ModelKey) -> Result<Box<dyn Engine>> {
    let spec = models::get(&key.model_id).ok_or_else(|| {
        EngineError::failed(format!(
            "Unknown model {:?}; choose one of {}",
            key.model_id,
            models::catalog::ids().join(", ")
        ))
    })?;
    let backend = match &key.backend {
        Some(b) => spec
            .backend_names()
            .find(|x| x == b)
            .ok_or_else(|| EngineError::failed(format!("{} has no {b} backend.", spec.display_name)))?,
        None => best_backend(spec).ok_or_else(|| {
            EngineError::failed(format!("No backend for {} can run on this machine.", spec.display_name))
        })?,
    };
    let (ok, why) = backend_available(backend);
    if !ok {
        return Err(EngineError::Failed(why));
    }
    match (spec.id, backend) {
        ("nara-mini-v1", "onnx") => Ok(Box::new(NaraEngine::new(spec, &key.options))),
        ("howard-0.6b", "gguf") => Ok(Box::new(HowardGgufEngine::new(spec, &key.options))),
        ("howard-0.6b", "mlx") => Ok(Box::new(HowardMlxEngine::new(spec, &key.options))),
        ("neutts-mini-1", "neutts") => Ok(Box::new(NeuttsEngine::new(spec, &key.options))),
        _ => Err(EngineError::failed(format!("{} has no {backend} backend.", spec.display_name))),
    }
}
