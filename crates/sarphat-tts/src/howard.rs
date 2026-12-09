//! Howard 0.6B GGUF via the pinned qwentts.cpp build (port of `howard_gguf.py`).
//!
//! Preferred: `sarphat-tts-server` (native/qwentts/), a resident process that
//! loads the model once and serves one segment per stdin line. Cancellation is
//! cooperative (a cancel line) with a kill if the server does not answer in time.
//! Fallback: the stock `qwen-tts` CLI once per segment (reloads the model each
//! call), when the server is missing, fails to start, or `SARPHAT_GGUF_RESIDENT=0`.

use std::{
    collections::VecDeque,
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, Command, Stdio},
    sync::{
        mpsc::{self, Receiver, RecvTimeoutError},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};

use sarphat_core::models::{download, ModelSpec};

use crate::{
    audio,
    engine::{user_voices, CancelToken, Engine, EngineError, EngineOptions, Result, Voice, VoiceKind},
};

const EXE: &str = if cfg!(windows) { "qwen-tts.exe" } else { "qwen-tts" };
const SERVER_EXE: &str = if cfg!(windows) { "sarphat-tts-server.exe" } else { "sarphat-tts-server" };
pub const SAMPLING_ARGS: [&str; 10] =
    ["--temp", "0.65", "--top-p", "0.90", "--rep-pen", "1.05", "--sub-temp", "0.15", "--max-new", "340"];
const START_TIMEOUT: Duration = Duration::from_secs(180);
const CANCEL_GRACE: Duration = Duration::from_secs(5);

pub(crate) fn no_window(cmd: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    cmd
}

/// Where the runtime may be: the override, next to the executable (`bin/`, and
/// the macOS bundle's Resources), the repo's `bin/` or qwentts build (dev runs,
/// found by walking up from the executable and the working directory), PATH.
pub(crate) fn candidates(exe: &str, env: &str) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Ok(p) = std::env::var(env) {
        if !p.is_empty() {
            out.push(PathBuf::from(p));
        }
    }
    let mut roots: Vec<PathBuf> = Vec::new();
    if let Some(dir) = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf)) {
        out.push(dir.join(exe));
        out.push(dir.join("bin").join(exe));
        out.push(dir.join("../Resources/bin").join(exe));
        roots.extend(dir.ancestors().map(Path::to_path_buf));
    }
    if let Ok(cwd) = std::env::current_dir() {
        roots.extend(cwd.ancestors().map(Path::to_path_buf));
    }
    for root in roots {
        out.push(root.join("bin").join(exe));
        out.push(root.join("vendor/qwentts.cpp/build/bin").join(exe));
        out.push(root.join("vendor/qwentts.cpp/build").join(exe));
    }
    if let Some(path) = std::env::var_os("PATH") {
        out.extend(std::env::split_paths(&path).map(|d| d.join(exe)));
    }
    out
}

pub(crate) fn is_executable(p: &Path) -> bool {
    let Ok(meta) = p.metadata() else { return false };
    if !meta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    true
}

pub fn find_binary() -> Option<PathBuf> {
    candidates(EXE, "SARPHAT_QWENTTS").into_iter().find(|p| is_executable(p))
}

pub fn find_server() -> Option<PathBuf> {
    if std::env::var("SARPHAT_GGUF_RESIDENT").is_ok_and(|v| v == "0") {
        return None;
    }
    candidates(SERVER_EXE, "SARPHAT_QWENTTS_SERVER").into_iter().find(|p| is_executable(p))
}

/// The server died or could not start; the CLI path may still work.
#[derive(Debug)]
pub(crate) struct ServerError(pub(crate) String);

/// One `sarphat-tts-server` with the model loaded (protocol in
/// native/qwentts/sarphat-tts-server.cpp): `S\t<id>\t<seed>\t<ref.wav>\t<out.f32>\t<text>`
/// → `OK|ERR|CANCELLED\t<id>[\t<msg>]`; `C\t<id>` cancels; `Q` quits.
pub(crate) struct ResidentServer {
    /// Executable name for messages.
    label: &'static str,
    pub(crate) cmd: Vec<String>,
    child: Child,
    stdin: ChildStdin,
    lines: Receiver<String>,
    stderr: Arc<Mutex<VecDeque<String>>>,
    tmp: tempfile::TempDir,
    next_id: u64,
    pub(crate) sample_rate: u32,
}

impl ResidentServer {
    pub(crate) fn start(label: &'static str, cmd: Vec<String>) -> std::result::Result<Self, ServerError> {
        let mut command = Command::new(&cmd[0]);
        command.args(&cmd[1..]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = no_window(&mut command).spawn().map_err(|e| ServerError(format!("{}: {e}", cmd[0])))?;
        let stdin = child.stdin.take().unwrap();
        let (tx, lines) = mpsc::channel();
        let stdout = child.stdout.take().unwrap();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                if tx.send(line.trim_end_matches('\r').to_string()).is_err() {
                    break;
                }
            }
        });
        let stderr = Arc::new(Mutex::new(VecDeque::with_capacity(40)));
        let err_buf = stderr.clone();
        let err_pipe = child.stderr.take().unwrap();
        std::thread::spawn(move || {
            for line in BufReader::new(err_pipe).lines().map_while(std::result::Result::ok) {
                let mut q = err_buf.lock().unwrap_or_else(|e| e.into_inner());
                if q.len() == 40 {
                    q.pop_front();
                }
                q.push_back(line.trim_end().to_string());
            }
        });
        let tmp = tempfile::Builder::new().prefix("sarphat-tts-").tempdir().map_err(|e| ServerError(e.to_string()))?;
        let mut server = Self { label, cmd, child, stdin, lines, stderr, tmp, next_id: 1, sample_rate: 24000 };
        match server.lines.recv_timeout(START_TIMEOUT) {
            Ok(line) if line.starts_with("READY") => {
                if let Some(rate) = line.split('\t').nth(1).and_then(|r| r.parse().ok()) {
                    server.sample_rate = rate;
                }
                Ok(server)
            }
            _ => {
                let tail = server.stderr_tail();
                server.kill();
                Err(ServerError(format!("{} did not start: {tail}", server.label)))
            }
        }
    }

    fn stderr_tail(&self) -> String {
        let q = self.stderr.lock().unwrap_or_else(|e| e.into_inner());
        let joined = q.iter().skip(q.len().saturating_sub(6)).cloned().collect::<Vec<_>>().join(" | ");
        let n = joined.chars().count();
        joined.chars().skip(n.saturating_sub(400)).collect()
    }

    pub(crate) fn alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    fn send(&mut self, line: &str) -> std::result::Result<(), ServerError> {
        self.stdin.write_all(format!("{line}\n").as_bytes()).and_then(|_| self.stdin.flush()).map_err(|e| {
            ServerError(format!(
                "{} is gone: {}",
                self.label,
                Some(self.stderr_tail()).filter(|t| !t.is_empty()).unwrap_or(e.to_string())
            ))
        })
    }

    /// Next line, `Ok(None)` when `cancel` fires first; `Err(true)` on EOF, `Err(false)` on timeout.
    fn next_line(&self, timeout: Duration, cancel: Option<&CancelToken>) -> std::result::Result<Option<String>, bool> {
        let deadline = Instant::now() + timeout;
        loop {
            if cancel.is_some_and(CancelToken::is_cancelled) {
                return Ok(None);
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(false);
            }
            match self.lines.recv_timeout(left.min(Duration::from_millis(100))) {
                Ok(l) => return Ok(Some(l)),
                Err(RecvTimeoutError::Timeout) => continue,
                Err(RecvTimeoutError::Disconnected) => return Err(true),
            }
        }
    }

    pub(crate) fn synthesize(
        &mut self,
        text: &str,
        ref_wav: &Path,
        seed: Option<i64>,
        cancel: &CancelToken,
    ) -> std::result::Result<Result<Vec<f32>>, ServerError> {
        let rid = self.next_id.to_string();
        self.next_id += 1;
        let out = self.tmp.path().join(format!("{rid}.f32"));
        let clean = text.replace('\t', " ").split_whitespace().collect::<Vec<_>>().join(" ");
        let req =
            ["S", &rid, &seed.unwrap_or(-1).to_string(), &ref_wav.to_string_lossy(), &out.to_string_lossy(), &clean]
                .join("\t");
        self.send(&req)?;
        let result = self.await_reply(&rid, &out, cancel);
        let _ = std::fs::remove_file(&out);
        result
    }

    fn await_reply(
        &mut self,
        rid: &str,
        out: &Path,
        cancel: &CancelToken,
    ) -> std::result::Result<Result<Vec<f32>>, ServerError> {
        let mut cancel_deadline: Option<Instant> = None;
        loop {
            let line = match cancel_deadline {
                Some(deadline) => match self.next_line(deadline.saturating_duration_since(Instant::now()), None) {
                    Ok(Some(l)) => l,
                    _ => {
                        // No answer to the cancel: drop the process.
                        self.kill();
                        return Ok(Err(EngineError::Cancelled));
                    }
                },
                None => match self.next_line(Duration::from_secs(3600), Some(cancel)) {
                    Ok(Some(l)) => l,
                    Ok(None) => {
                        cancel_deadline = Some(Instant::now() + CANCEL_GRACE);
                        if self.send(&format!("C\t{rid}")).is_err() {
                            return Ok(Err(EngineError::Cancelled));
                        }
                        continue;
                    }
                    Err(_) => {
                        let tail = self.stderr_tail();
                        self.kill();
                        return Err(ServerError(format!("{} stopped: {tail}", self.label)));
                    }
                },
            };
            let parts: Vec<&str> = line.splitn(3, '\t').collect();
            if parts.len() < 2 || parts[1] != rid {
                continue; // stale reply to an earlier request
            }
            if cancel_deadline.is_some() {
                return Ok(Err(EngineError::Cancelled));
            }
            return Ok(match parts[0] {
                "OK" => std::fs::read(out)
                    .map(|b| b.chunks_exact(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())).collect())
                    .map_err(|e| EngineError::failed(format!("{} output: {e}", self.label))),
                "CANCELLED" => Err(EngineError::Cancelled),
                _ => Err(EngineError::failed(format!(
                    "{} failed: {}",
                    self.label,
                    parts.get(2).unwrap_or(&line.as_str())
                ))),
            });
        }
    }

    fn kill(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }

    pub(crate) fn close(mut self) {
        if self.alive() && self.send("Q").is_ok() {
            let deadline = Instant::now() + Duration::from_secs(3);
            while Instant::now() < deadline && self.alive() {
                std::thread::sleep(Duration::from_millis(50));
            }
        }
        self.kill();
    }
}

pub struct HowardGgufEngine {
    spec: &'static ModelSpec,
    quant: String,
    seed: Option<i64>,
    pub extra_args: Vec<String>,
    binary: Option<PathBuf>,
    server_bin: Option<PathBuf>,
    server: Option<ResidentServer>,
    /// Startup failed once: stay on the CLI path.
    server_failed: bool,
}

impl HowardGgufEngine {
    pub fn new(spec: &'static ModelSpec, options: &EngineOptions) -> Self {
        Self {
            spec,
            quant: options.quant.clone().unwrap_or_else(|| "Q8_0".into()),
            seed: options.seed,
            extra_args: Vec::new(),
            binary: None,
            server_bin: None,
            server: None,
            server_failed: false,
        }
    }

    fn root(&self) -> PathBuf {
        download::backend_dir(self.spec.id, "gguf")
    }

    pub fn model_path(&self) -> PathBuf {
        let have = download::installed_groups(self.spec, "gguf");
        let quant = if have.contains(&self.quant.as_str()) {
            self.quant.as_str()
        } else {
            have.first().copied().unwrap_or(&self.quant)
        };
        self.root().join("gguf").join(format!("Howard-0.6B-{quant}.gguf"))
    }

    pub fn codec_path(&self) -> PathBuf {
        self.root().join("gguf").join("Howard-12Hz-codec-Q8_0.gguf")
    }

    fn model_args(&self) -> Vec<String> {
        let mut a: Vec<String> = vec![
            "--model".into(),
            self.model_path().to_string_lossy().into(),
            "--codec".into(),
            self.codec_path().to_string_lossy().into(),
        ];
        a.extend(["--lang", "auto"].iter().map(|s| s.to_string()));
        a
    }

    /// Resident server invocation; the seed travels with each request.
    pub fn server_command(&self) -> Vec<String> {
        let mut cmd = vec![self.server_bin.as_ref().map_or(String::new(), |p| p.to_string_lossy().into())];
        cmd.extend(self.model_args());
        cmd.extend(SAMPLING_ARGS.iter().map(|s| s.to_string()));
        cmd.extend(self.extra_args.iter().cloned());
        cmd
    }

    /// Per-call CLI invocation (fallback path).
    pub fn cli_command(&self, ref_wav: &Path, out_wav: &Path) -> Vec<String> {
        let mut cmd = vec![self.binary.as_ref().map_or(String::new(), |p| p.to_string_lossy().into())];
        let mut args = self.model_args();
        args.splice(4..4, ["--ref-wav".to_string(), ref_wav.to_string_lossy().into()]);
        cmd.extend(args);
        cmd.extend(SAMPLING_ARGS.iter().map(|s| s.to_string()));
        cmd.extend(["-o".to_string(), out_wav.to_string_lossy().into()]);
        if let Some(seed) = self.seed {
            cmd.extend(["--seed".to_string(), seed.to_string()]);
        }
        cmd.extend(self.extra_args.iter().cloned());
        cmd
    }

    fn ensure_server(&mut self) -> Result<bool> {
        if self.server_bin.is_none() || self.server_failed {
            return Ok(false);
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
            match ResidentServer::start("sarphat-tts-server", cmd) {
                Ok(s) => self.server = Some(s),
                Err(ServerError(msg)) => {
                    self.server_failed = self.binary.is_some();
                    if !self.server_failed {
                        return Err(EngineError::Failed(msg));
                    }
                    return Ok(false);
                }
            }
        }
        Ok(true)
    }

    fn synthesize_cli(&mut self, text: &str, ref_wav: &Path, cancel: &CancelToken) -> Result<(Vec<f32>, u32)> {
        let tmp = tempfile::Builder::new().prefix("sarphat-gguf-").tempdir().map_err(EngineError::failed)?;
        let out = tmp.path().join("out.wav");
        let cmd = self.cli_command(ref_wav, &out);
        let mut command = Command::new(&cmd[0]);
        command.args(&cmd[1..]).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped());
        let mut child = no_window(&mut command).spawn().map_err(|e| EngineError::failed(format!("qwen-tts: {e}")))?;
        let mut stdin = child.stdin.take().unwrap();
        let _ = stdin.write_all(text.as_bytes());
        drop(stdin);
        let mut err_pipe = child.stderr.take().unwrap();
        let err_reader = std::thread::spawn(move || {
            let mut s = String::new();
            let _ = std::io::Read::read_to_string(&mut err_pipe, &mut s);
            s
        });
        let status = loop {
            if let Some(st) = child.try_wait().map_err(EngineError::failed)? {
                break st;
            }
            if cancel.is_cancelled() {
                let _ = child.kill();
                let _ = child.wait();
                return Err(EngineError::Cancelled);
            }
            std::thread::sleep(Duration::from_millis(200));
        };
        let err = err_reader.join().unwrap_or_default();
        if !status.success() || !out.exists() {
            let tail: String = err.trim().chars().rev().take(400).collect::<Vec<_>>().into_iter().rev().collect();
            return Err(EngineError::failed(format!("qwen-tts failed ({}): {tail}", status.code().unwrap_or(-1))));
        }
        audio::read_wav(&out).map_err(|e| EngineError::failed(format!("qwen-tts output: {e}")))
    }
}

impl Engine for HowardGgufEngine {
    fn spec(&self) -> &'static ModelSpec {
        self.spec
    }

    fn backend(&self) -> &'static str {
        "gguf"
    }

    fn load(&mut self, progress: &mut dyn FnMut(&str)) -> Result<()> {
        self.binary = find_binary();
        self.server_bin = find_server();
        if self.binary.is_none() && self.server_bin.is_none() {
            return Err(EngineError::failed("The qwen-tts runtime for Howard GGUF is not installed."));
        }
        if !self.model_path().exists() || !self.codec_path().exists() {
            return Err(EngineError::failed("Howard 0.6B (GGUF) is not downloaded yet."));
        }
        if self.server_bin.is_some() && !self.server_failed {
            progress("Loading Howard (GGUF)…");
            self.ensure_server()?;
        }
        progress("Howard (GGUF) ready");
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
        if self.binary.is_none() && self.server_bin.is_none() {
            self.load(&mut |_| {})?;
        }
        let Some(ref_wav) = voice.ref_audio.clone().filter(|p| p.exists()) else {
            return Err(EngineError::failed(format!("Reference clip for voice {:?} is missing.", voice.name)));
        };
        let mut result: Option<(Vec<f32>, u32)> = None;
        if self.ensure_server()? {
            let server = self.server.as_mut().unwrap();
            let rate = server.sample_rate;
            match server.synthesize(text, &ref_wav, self.seed, cancel) {
                Ok(r) => result = Some((r?, rate)),
                Err(ServerError(msg)) => {
                    // Crashed mid-request: drop it (restarted next call); use the CLI for this one.
                    self.server = None;
                    if self.binary.is_none() {
                        return Err(EngineError::Failed(msg));
                    }
                }
            }
        }
        let (samples, sr) = match result {
            Some(r) => r,
            None => self.synthesize_cli(text, &ref_wav, cancel)?,
        };
        Ok(audio::resample_linear(&samples, sr, self.spec.sample_rate))
    }

    fn close(&mut self) {
        if let Some(s) = self.server.take() {
            s.close();
        }
    }
}

impl Drop for HowardGgufEngine {
    fn drop(&mut self) {
        self.close();
    }
}
