//! Model downloads: resumable per-file HTTP downloads from the Hugging Face
//! Hub, with byte progress, cancel, SHA-256 verification, delete and disk usage.
//! Port of `sarphat/tts/download.py`, with the same files on disk:
//! `<data>/models/<model id>/<backend>/<repo path>`. A partial file is kept as
//! `<name>.part` and resumed with an HTTP Range request.

use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

use sha2::{Digest, Sha256};

use super::catalog::{BackendFiles, GroupMode, ModelSpec, RemoteFile, RepoType};
use crate::paths;

const CHUNK: usize = 1 << 20;
/// Kept free on top of what a download needs.
const SPARE_BYTES: u64 = 50_000_000;

#[derive(Debug, thiserror::Error)]
pub enum DownloadError {
    #[error("Download cancelled.")]
    Cancelled,
    #[error("{0}")]
    Failed(String),
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Progress {
    pub done: u64,
    pub total: u64,
    pub file: String,
    pub file_done: u64,
    pub file_total: u64,
    pub bytes_per_second: f64,
}

impl Progress {
    pub fn fraction(&self) -> f64 {
        if self.total == 0 {
            0.0
        } else {
            self.done as f64 / self.total as f64
        }
    }

    /// Seconds left; `None` before any speed is known.
    pub fn eta_seconds(&self) -> Option<f64> {
        (self.bytes_per_second > 0.0).then(|| (self.total.saturating_sub(self.done)) as f64 / self.bytes_per_second)
    }
}

pub fn backend_dir(model_id: &str, backend: &str) -> PathBuf {
    paths::models_dir().join(model_id).join(backend)
}

pub fn local_path(model_id: &str, backend: &str, f: &RemoteFile) -> PathBuf {
    let mut p = backend_dir(model_id, backend);
    p.extend(f.path.split('/'));
    p
}

fn part_path(dest: &Path) -> PathBuf {
    let mut name = dest.file_name().unwrap_or_default().to_os_string();
    name.push(".part");
    dest.with_file_name(name)
}

/// `huggingface_hub.hf_hub_url`, or the file's place on its own server.
pub fn url(bf: &BackendFiles, f: &RemoteFile) -> String {
    let repo = if f.repo.is_empty() { bf.repo } else { f.repo };
    let revision = if f.revision.is_empty() { bf.revision } else { f.revision };
    let enc = |s: &str| percent_encoding::utf8_percent_encode(s, PATH_SET).to_string();
    let prefix = match f.repo_type {
        RepoType::Model => "",
        RepoType::Space => "spaces/",
        RepoType::Url => return format!("{repo}/{}", enc(f.path)),
    };
    format!("https://huggingface.co/{prefix}{repo}/resolve/{}/{}", enc(revision), enc(f.path))
}

/// Characters `urllib.parse.quote(safe="/")` leaves alone, plus '/'.
const PATH_SET: &percent_encoding::AsciiSet =
    &percent_encoding::NON_ALPHANUMERIC.remove(b'/').remove(b'-').remove(b'_').remove(b'.').remove(b'~');

pub fn installed_groups(spec: &ModelSpec, backend: &str) -> Vec<&'static str> {
    let Some(bf) = spec.backend(backend) else { return vec![] };
    bf.groups
        .iter()
        .filter(|(_, files)| files.iter().all(|f| local_path(spec.id, backend, f).exists()))
        .map(|(g, _)| *g)
        .collect()
}

/// Common files present and (given groups, else at least one group if any exist) installed.
pub fn is_installed(spec: &ModelSpec, backend: &str, groups: Option<&[&str]>) -> bool {
    let Some(bf) = spec.backend(backend) else { return false };
    if !bf.common.iter().all(|f| local_path(spec.id, backend, f).exists()) {
        return false;
    }
    let have = installed_groups(spec, backend);
    match groups {
        Some(gs) => gs.iter().all(|g| have.contains(g)),
        None => bf.groups.is_empty() || !have.is_empty(),
    }
}

pub fn installed_backends(spec: &ModelSpec) -> Vec<&'static str> {
    spec.backend_names().filter(|b| is_installed(spec, b, None)).collect()
}

fn dir_size(p: &Path) -> u64 {
    let Ok(rd) = fs::read_dir(p) else { return 0 };
    rd.flatten()
        .map(|e| match e.file_type() {
            Ok(t) if t.is_dir() => dir_size(&e.path()),
            Ok(t) if t.is_file() => e.metadata().map(|m| m.len()).unwrap_or(0),
            _ => 0,
        })
        .sum()
}

/// Bytes used by one model's files, or by all models.
pub fn disk_usage(model_id: Option<&str>) -> u64 {
    let root = paths::models_dir();
    dir_size(&model_id.map_or(root.clone(), |m| root.join(m)))
}

/// Free bytes on the disk holding `path` (or its nearest existing ancestor).
pub fn free_space(path: &Path) -> std::io::Result<u64> {
    let mut p = path;
    while !p.exists() {
        match p.parent() {
            Some(parent) => p = parent,
            None => break,
        }
    }
    fs4::available_space(p)
}

pub fn sha256_file(path: &Path, cancel: Option<&AtomicBool>) -> Result<String, DownloadError> {
    let mut h = Sha256::new();
    let mut fh = fs::File::open(path)?;
    let mut buf = vec![0u8; CHUNK * 4];
    loop {
        if cancel.is_some_and(|c| c.load(Ordering::Relaxed)) {
            return Err(DownloadError::Cancelled);
        }
        let n = fh.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// Delete a model, one backend of it, or some groups (voices / quantizations).
pub fn remove(spec: &ModelSpec, backend: Option<&str>, groups: Option<&[&str]>) -> std::io::Result<()> {
    match (backend, groups) {
        (Some(b), Some(gs)) => {
            if let Some(bf) = spec.backend(b) {
                for f in gs.iter().filter_map(|g| bf.group(g)).flatten() {
                    let _ = fs::remove_file(local_path(spec.id, b, f));
                }
            }
            Ok(())
        }
        _ => {
            let target = match backend {
                Some(b) => backend_dir(spec.id, b),
                None => paths::models_dir().join(spec.id),
            };
            match fs::remove_dir_all(target) {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
                r => r,
            }
        }
    }
}

/// The groups `download` fetches when none are named: all of them, or the
/// first alternative for one-of backends.
pub fn default_groups(bf: &BackendFiles) -> Vec<&'static str> {
    match bf.group_mode {
        GroupMode::Any => bf.group_names().collect(),
        GroupMode::One => bf.group_names().take(1).collect(),
    }
}

fn agent() -> ureq::Agent {
    // ring's provider is deprecated only for lacking post-quantum key exchange,
    // which public model downloads don't need; aws-lc would add a C/CMake build.
    #[allow(deprecated)]
    let crypto = std::sync::Arc::new(rustls::crypto::ring::default_provider());
    let tls = ureq::tls::TlsConfig::builder()
        .provider(ureq::tls::TlsProvider::Rustls)
        .unversioned_rustls_crypto_provider(crypto)
        .build();
    ureq::Agent::config_builder()
        .tls_config(tls)
        .http_status_as_error(false)
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_recv_response(Some(Duration::from_secs(60)))
        .timeout_recv_body(None)
        .user_agent(concat!("sarphat/", env!("CARGO_PKG_VERSION")))
        .build()
        .into()
}

/// One fetch attempt: Ok(true) when the `.part` file is complete.
enum Attempt {
    Done,
    Retry(String),
}

/// Fetch every missing file for a model/backend (and the chosen groups).
pub fn download(
    spec: &ModelSpec,
    backend: &str,
    groups: Option<&[&str]>,
    mut progress: impl FnMut(&Progress),
    cancel: &AtomicBool,
) -> Result<PathBuf, DownloadError> {
    download_with(spec, backend, groups, &mut progress, cancel, true, 3)
}

#[allow(clippy::too_many_arguments)]
pub fn download_with(
    spec: &ModelSpec,
    backend: &str,
    groups: Option<&[&str]>,
    progress: &mut dyn FnMut(&Progress),
    cancel: &AtomicBool,
    verify: bool,
    retries: u32,
) -> Result<PathBuf, DownloadError> {
    let bf = spec
        .backend(backend)
        .ok_or_else(|| DownloadError::Failed(format!("{} has no {backend} backend.", spec.display_name)))?;
    let groups: Vec<&str> = match groups {
        Some(g) => g.to_vec(),
        None => default_groups(bf),
    };
    let files = bf.files(Some(&groups));
    let total: u64 = files.iter().map(|f| f.size).sum();
    let root = backend_dir(spec.id, backend);
    fs::create_dir_all(&root)?;

    let missing: Vec<&RemoteFile> = files.iter().filter(|f| !local_path(spec.id, backend, f).exists()).collect();
    let partial: u64 = missing
        .iter()
        .filter_map(|f| fs::metadata(part_path(&local_path(spec.id, backend, f))).ok())
        .map(|m| m.len())
        .sum();
    let need = missing.iter().map(|f| f.size).sum::<u64>().saturating_sub(partial);
    if need > 0 {
        let free = free_space(&root)?;
        if free < need + SPARE_BYTES {
            return Err(DownloadError::Failed(format!(
                "{} needs {:.1} GB free disk space — {:.1} GB available.",
                spec.display_name,
                need as f64 / 1e9,
                free as f64 / 1e9
            )));
        }
    }

    let mut done = total - missing.iter().map(|f| f.size).sum::<u64>();
    let started = Instant::now();
    let mut fetched = 0u64;
    let agent = agent();
    let token = std::env::var("HF_TOKEN").ok().filter(|t| !t.is_empty());
    let cancelled = || cancel.load(Ordering::Relaxed);

    let mut report = |done: u64, fetched: u64, name: &str, fdone: u64, ftotal: u64| {
        let elapsed = started.elapsed().as_secs_f64().max(1e-3);
        progress(&Progress {
            done: (done + fdone).min(total),
            total,
            file: name.to_string(),
            file_done: fdone,
            file_total: ftotal,
            bytes_per_second: fetched as f64 / elapsed,
        });
    };

    for f in missing {
        let dest = local_path(spec.id, backend, f);
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent)?;
        }
        let part = part_path(&dest);
        let url = url(bf, f);
        let mut attempt = 0;
        loop {
            if cancelled() {
                return Err(DownloadError::Cancelled);
            }
            let outcome = (|| -> Result<Attempt, DownloadError> {
                let mut have = fs::metadata(&part).map(|m| m.len()).unwrap_or(0);
                let mut req = agent.get(&url);
                if have > 0 {
                    req = req.header("Range", &format!("bytes={have}-"));
                }
                // The Hugging Face token goes to Hugging Face only.
                if let Some(t) = token.as_ref().filter(|_| f.repo_type != RepoType::Url) {
                    req = req.header("Authorization", &format!("Bearer {t}"));
                }
                let resp = match req.call() {
                    Ok(r) => r,
                    Err(e) => return Ok(Attempt::Retry(e.to_string())),
                };
                let status = resp.status().as_u16();
                if status == 416 {
                    return Ok(Attempt::Done); // already complete
                }
                if status != 200 && status != 206 {
                    return Err(DownloadError::Failed(format!("Download of {} failed: HTTP {status}", f.path)));
                }
                if status == 200 && have > 0 {
                    have = 0; // server ignored the range: start over
                }
                let length: u64 = resp
                    .headers()
                    .get("content-length")
                    .and_then(|v| v.to_str().ok())
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(0);
                let ftotal = if length + have > 0 { length + have } else { f.size };
                let mut out =
                    fs::OpenOptions::new().create(true).write(true).append(have > 0).truncate(have == 0).open(&part)?;
                let mut body = resp.into_body().into_reader();
                let mut buf = vec![0u8; CHUNK];
                let mut fdone = have;
                let mut last = Instant::now() - Duration::from_secs(1);
                loop {
                    if cancelled() {
                        return Err(DownloadError::Cancelled);
                    }
                    let n = match body.read(&mut buf) {
                        Ok(0) => break,
                        Ok(n) => n,
                        Err(e) => return Ok(Attempt::Retry(e.to_string())),
                    };
                    out.write_all(&buf[..n])?;
                    fdone += n as u64;
                    fetched += n as u64;
                    if last.elapsed() > Duration::from_millis(200) {
                        last = Instant::now();
                        report(done, fetched, f.path, fdone, ftotal);
                    }
                }
                out.flush()?;
                if length > 0 && fdone < ftotal {
                    return Ok(Attempt::Retry(format!("connection closed at {fdone} of {ftotal} bytes")));
                }
                Ok(Attempt::Done)
            })();
            match outcome {
                Ok(Attempt::Done) => break,
                Ok(Attempt::Retry(why)) => {
                    attempt += 1;
                    if attempt > retries {
                        return Err(DownloadError::Failed(format!(
                            "Network error while downloading {}: {why}",
                            f.path
                        )));
                    }
                    let wait = Duration::from_secs(10.min(1u64 << attempt));
                    let until = Instant::now() + wait;
                    while Instant::now() < until {
                        if cancelled() {
                            return Err(DownloadError::Cancelled);
                        }
                        std::thread::sleep(Duration::from_millis(100));
                    }
                }
                Err(e) => return Err(e),
            }
        }

        if verify && !f.sha256.is_empty() {
            report(done, fetched, &format!("{} (verifying)", f.path), f.size, f.size);
            let digest = sha256_file(&part, Some(cancel))?;
            if digest != f.sha256 {
                let _ = fs::remove_file(&part);
                return Err(DownloadError::Failed(format!(
                    "Checksum mismatch for {}; the partial file was removed, please retry.",
                    f.path
                )));
            }
        }
        fs::rename(&part, &dest)?;
        done += f.size;
        report(done, fetched, f.path, 0, 0);
    }
    progress(&Progress { done: total, total, file: String::new(), file_done: 0, file_total: 0, bytes_per_second: 0.0 });
    Ok(root)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::catalog::{HOWARD, NARA, NEUTTS};

    #[test]
    fn hub_urls() {
        let bf = NARA.backend("onnx").unwrap();
        assert_eq!(
            url(bf, &bf.group("shoon").unwrap()[0]),
            "https://huggingface.co/YeeNyunn/nara-mini-v1/resolve/3bb67349a64aa700c48964687f02c69635d4eeb9/onnx/shoon/encoder.onnx"
        );
        let g = HOWARD.backend("gguf").unwrap();
        assert_eq!(
            url(g, &g.common[1]),
            "https://huggingface.co/spaces/aungzaythant/Howard-0.6B/resolve/main/static/assets/voice-female.wav"
        );
        let u = NEUTTS.backend("neutts").unwrap();
        assert_eq!(url(u, &u.common[1]), "https://sagarwar-files.myanmars.app/models/neutts-mini-1/nora.mtv");
    }
}
