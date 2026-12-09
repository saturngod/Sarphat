//! Howard 0.6B on MLX (Apple silicon only), in-process: the model runs inside
//! Sarphat through mlx-rs (Metal), with no helper program to install. Windows
//! and Linux use Howard GGUF instead.

use std::path::PathBuf;

use sarphat_core::models::{download, ModelSpec};

use crate::engine::{user_voices, CancelToken, Engine, EngineError, EngineOptions, Result, Voice, VoiceKind};

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
mod bpe;
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
mod codec;
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
mod model;
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
mod nn;
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
mod speaker;
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
mod talker;

/// Whether Howard on MLX can run here: an Apple silicon Mac, with MLX's GPU kernels
/// (mlx.metallib) found. The standalone CLI download ships without them.
pub fn available() -> bool {
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    {
        model::gpu_ready()
    }
    #[cfg(not(all(target_os = "macos", target_arch = "aarch64")))]
    {
        false
    }
}

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
struct Loaded(model::Howard);

// MLX arrays are reference-counted handles to immutable buffers. The engine
// is used by one worker thread at a time (it is moved, never shared).
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
unsafe impl Send for Loaded {}

pub struct HowardMlxEngine {
    spec: &'static ModelSpec,
    seed: Option<i64>,
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    model: Option<Loaded>,
}

impl HowardMlxEngine {
    pub fn new(spec: &'static ModelSpec, options: &EngineOptions) -> Self {
        Self {
            spec,
            seed: options.seed,
            #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
            model: None,
        }
    }

    fn root(&self) -> PathBuf {
        download::backend_dir(self.spec.id, "mlx")
    }

    pub fn model_dir(&self) -> PathBuf {
        self.root().join("mlx")
    }
}

impl Engine for HowardMlxEngine {
    fn spec(&self) -> &'static ModelSpec {
        self.spec
    }

    fn backend(&self) -> &'static str {
        "mlx"
    }

    fn load(&mut self, progress: &mut dyn FnMut(&str)) -> Result<()> {
        if !download::is_installed(self.spec, "mlx", None) {
            return Err(EngineError::failed("Howard 0.6B is not downloaded yet."));
        }
        #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
        {
            if self.model.is_none() {
                progress("Loading Howard…");
                let m = model::Howard::load(&self.model_dir()).map_err(EngineError::Failed)?;
                self.model = Some(Loaded(m));
            }
            progress("Howard ready");
            Ok(())
        }
        #[cfg(not(all(target_os = "macos", target_arch = "aarch64")))]
        {
            let _ = progress;
            Err(EngineError::failed("Howard on MLX needs a Mac with Apple silicon."))
        }
    }

    fn voices(&self) -> Vec<Voice> {
        let root = self.root();
        let mut out: Vec<Voice> = self
            .spec
            .presets
            .iter()
            .filter(|p| root.join(p.file).exists())
            .map(|p| Voice {
                id: p.id.into(),
                name: p.name.into(),
                kind: VoiceKind::Reference,
                ref_audio: Some(root.join(p.file)),
            })
            .collect();
        out.extend(user_voices(self.spec.id));
        out
    }

    fn synthesize(&mut self, text: &str, voice: &Voice, cancel: &CancelToken) -> Result<Vec<f32>> {
        cancel.check()?;
        let Some(ref_wav) = voice.ref_audio.clone().filter(|p| p.exists()) else {
            return Err(EngineError::failed(format!("Reference clip for voice {:?} is missing.", voice.name)));
        };
        #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
        {
            if self.model.is_none() {
                self.load(&mut |_| {})?;
            }
            let seed = match self.seed {
                Some(s) if s >= 0 => s as u64,
                _ => std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0, |d| d.as_nanos() as u64),
            };
            let target = self.spec.sample_rate;
            let m = &mut self.model.as_mut().unwrap().0;
            let rate = m.sample_rate;
            let text = text.trim();
            if text.is_empty() {
                return Ok(vec![]);
            }
            match m.synthesize(text, &ref_wav, seed, model::Sampling::default(), &|| cancel.is_cancelled()) {
                Ok(Some(samples)) => Ok(crate::audio::resample_linear(&samples, rate, target)),
                Ok(None) => Err(EngineError::Cancelled),
                Err(e) => Err(EngineError::Failed(e)),
            }
        }
        #[cfg(not(all(target_os = "macos", target_arch = "aarch64")))]
        {
            let _ = (text, ref_wav);
            Err(EngineError::failed("Howard on MLX needs a Mac with Apple silicon."))
        }
    }

    fn close(&mut self) {
        #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
        {
            self.model = None;
        }
    }
}
