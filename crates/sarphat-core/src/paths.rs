//! App data locations, identical to the Python app's (`platformdirs`,
//! app name "Sarphat", no author folder, not roaming), so an upgrade keeps the
//! user's library, models and settings. `SARPHAT_HOME` overrides everything.
//!
//! | OS | data | cache |
//! |---|---|---|
//! | macOS | `~/Library/Application Support/Sarphat` | `~/Library/Caches/Sarphat` |
//! | Windows | `%LOCALAPPDATA%\Sarphat` | `%LOCALAPPDATA%\Sarphat\Cache` |
//! | Linux | `$XDG_DATA_HOME/Sarphat` (`~/.local/share`) | `$XDG_CACHE_HOME/Sarphat` (`~/.cache`) |

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use serde::{de::DeserializeOwned, Serialize};

pub const APP_NAME: &str = "Sarphat";

fn home_override() -> Option<PathBuf> {
    std::env::var_os("SARPHAT_HOME").filter(|v| !v.is_empty()).map(PathBuf::from)
}

fn ensure(p: PathBuf) -> PathBuf {
    let _ = fs::create_dir_all(&p);
    p
}

/// The platformdirs `user_data_dir` path, without creating it.
pub fn platform_data_dir() -> PathBuf {
    // dirs::data_local_dir: macOS Application Support, Windows LocalAppData, Linux XDG_DATA_HOME.
    dirs::data_local_dir().unwrap_or_else(|| PathBuf::from(".")).join(APP_NAME)
}

/// The platformdirs `user_cache_dir` path, without creating it.
pub fn platform_cache_dir() -> PathBuf {
    let base = dirs::cache_dir().unwrap_or_else(|| PathBuf::from("."));
    if cfg!(windows) {
        base.join(APP_NAME).join("Cache")
    } else {
        base.join(APP_NAME)
    }
}

pub fn data_dir() -> PathBuf {
    ensure(home_override().unwrap_or_else(platform_data_dir))
}

pub fn cache_dir() -> PathBuf {
    ensure(home_override().map(|h| h.join("cache")).unwrap_or_else(platform_cache_dir))
}

pub fn models_dir() -> PathBuf {
    ensure(data_dir().join("models"))
}

pub fn voices_dir() -> PathBuf {
    ensure(data_dir().join("voices"))
}

pub fn library_dir() -> PathBuf {
    ensure(data_dir().join("library"))
}

/// Write via a temp file in the same folder, fsync, then rename over `path`.
pub fn atomic_write_bytes(path: &Path, data: &[u8]) -> io::Result<()> {
    let dir = path.parent().unwrap_or(Path::new("."));
    fs::create_dir_all(dir)?;
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("file");
    let mut tmp = tempfile::Builder::new().prefix(&format!(".{name}.")).suffix(".tmp").tempfile_in(dir)?;
    io::Write::write_all(&mut tmp, data)?;
    tmp.as_file().sync_all()?;
    tmp.persist(path).map_err(|e| e.error)?;
    Ok(())
}

/// JSON exactly as the Python app writes it: UTF-8, two-space indent.
pub fn to_json_pretty<T: Serialize>(obj: &T) -> serde_json::Result<Vec<u8>> {
    serde_json::to_vec_pretty(obj)
}

pub fn atomic_write_json<T: Serialize>(path: &Path, obj: &T) -> io::Result<()> {
    let data = to_json_pretty(obj).map_err(io::Error::other)?;
    atomic_write_bytes(path, &data)
}

/// Read JSON; any I/O or parse error gives `default` (like `paths.read_json`).
pub fn read_json<T: DeserializeOwned>(path: &Path, default: T) -> T {
    fs::read(path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(default)
}

/// `~/Music/Sarphat`, or `~/Sarphat Audiobooks` when there is no Music folder.
pub fn default_export_dir() -> PathBuf {
    let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("."));
    let music = home.join("Music");
    if music.exists() {
        music.join("Sarphat")
    } else {
        home.join("Sarphat Audiobooks")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn platform_paths_match_platformdirs() {
        let data = platform_data_dir();
        let cache = platform_cache_dir();
        let home = dirs::home_dir().unwrap();
        if cfg!(target_os = "macos") {
            assert_eq!(data, home.join("Library/Application Support/Sarphat"));
            assert_eq!(cache, home.join("Library/Caches/Sarphat"));
        } else if cfg!(target_os = "linux") {
            let xdg = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).unwrap_or(home.join(".local/share"));
            assert_eq!(data, xdg.join("Sarphat"));
        } else if cfg!(windows) {
            let local = PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap());
            assert_eq!(data, local.join("Sarphat"));
            assert_eq!(cache, local.join("Sarphat").join("Cache"));
        }
    }

    #[test]
    fn atomic_json_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("x.json");
        atomic_write_json(&p, &serde_json::json!({"a": "မ", "b": 1.0})).unwrap();
        let text = fs::read_to_string(&p).unwrap();
        assert_eq!(text, "{\n  \"a\": \"မ\",\n  \"b\": 1.0\n}");
        let v: serde_json::Value = read_json(&p, serde_json::Value::Null);
        assert_eq!(v["a"], "မ");
        assert_eq!(read_json(&dir.path().join("missing"), 7), 7);
    }
}
