//! Howard 0.6B on MLX (Apple silicon only) via `sarphat-mlx-server` (native/mlx/,
//! Swift + mlx-audio-swift). The server speaks the same line protocol as the GGUF
//! `sarphat-tts-server`, so this reuses its resident-process driver. There is no
//! per-call fallback: without the server the backend is unavailable.

use std::path::PathBuf;

use sarphat_core::models::{download, ModelSpec};

use crate::{
    audio,
    engine::{user_voices, CancelToken, Engine, EngineError, EngineOptions, Result, Voice, VoiceKind},
    howard::{candidates, is_executable, ResidentServer, ServerError},
};

const SERVER_EXE: &str = "sarphat-mlx-server";
/// Same sampling as the Python engine / Howard Space.
const SAMPLING_ARGS: [&str; 8] = ["--temp", "0.65", "--top-p", "0.90", "--rep-pen", "1.05", "--max-new", "340"];

/// The MLX server, when this is an Apple silicon Mac and it is installed
/// (`SARPHAT_MLX_SERVER` overrides; dev builds are found under native/mlx/).
pub fn find_server() -> Option<PathBuf> {
    if !cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        return None;
    }
    let mut c = candidates(SERVER_EXE, "SARPHAT_MLX_SERVER");
    if let Ok(cwd) = std::env::current_dir() {
        for root in cwd.ancestors() {
            c.push(root.join("native/mlx/.build/xcode/Build/Products/Release").join(SERVER_EXE));
        }
    }
    c.into_iter().find(|p| is_executable(p))
}

pub struct HowardMlxEngine {
    spec: &'static ModelSpec,
    seed: Option<i64>,
    server_bin: Option<PathBuf>,
    server: Option<ResidentServer>,
}

impl HowardMlxEngine {
    pub fn new(spec: &'static ModelSpec, options: &EngineOptions) -> Self {
        Self { spec, seed: options.seed, server_bin: None, server: None }
    }

    fn root(&self) -> PathBuf {
        download::backend_dir(self.spec.id, "mlx")
    }

    pub fn model_dir(&self) -> PathBuf {
        self.root().join("mlx")
    }

    pub fn server_command(&self) -> Vec<String> {
        let mut cmd = vec![
            self.server_bin.as_ref().map_or(String::new(), |p| p.to_string_lossy().into()),
            "--model".into(),
            self.model_dir().to_string_lossy().into(),
            "--lang".into(),
            "auto".into(),
        ];
        cmd.extend(SAMPLING_ARGS.iter().map(|s| s.to_string()));
        cmd
    }

    fn ensure_server(&mut self) -> Result<&mut ResidentServer> {
        if self.server_bin.is_none() {
            self.server_bin = find_server();
        }
        if self.server_bin.is_none() {
            return Err(EngineError::failed(
                "The MLX runtime for Howard is not installed (scripts/build_mlx_server.sh).",
            ));
        }
        let cmd = self.server_command();
        if let Some(mut s) = self.server.take() {
            if s.alive() && s.cmd == cmd {
                self.server = Some(s);
            } else {
                s.close();
            }
        }
        if self.server.is_none() {
            let s = ResidentServer::start(SERVER_EXE, cmd).map_err(|ServerError(m)| EngineError::Failed(m))?;
            self.server = Some(s);
        }
        Ok(self.server.as_mut().unwrap())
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
            return Err(EngineError::failed("Howard 0.6B (MLX) is not downloaded yet."));
        }
        progress("Loading Howard (MLX)…");
        self.ensure_server()?;
        progress("Howard (MLX) ready");
        Ok(())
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
        let seed = self.seed;
        let target = self.spec.sample_rate;
        let server = self.ensure_server()?;
        let rate = server.sample_rate;
        match server.synthesize(text, &ref_wav, seed, cancel) {
            Ok(r) => Ok(audio::resample_linear(&r?, rate, target)),
            Err(ServerError(msg)) => {
                // Crashed mid-request: drop it; the next call starts a fresh one.
                self.server = None;
                Err(EngineError::Failed(msg))
            }
        }
    }

    fn close(&mut self) {
        if let Some(s) = self.server.take() {
            s.close();
        }
    }
}

impl Drop for HowardMlxEngine {
    fn drop(&mut self) {
        self.close();
    }
}
