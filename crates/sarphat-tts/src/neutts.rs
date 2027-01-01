//! NeuTTS Mini 1 (English) on Neuphonic's own C runtime, CPU only: the same engine, voices
//! and settings as Sagarwar's iOS app.
//!
//! The runtime is a shared library (`scripts/build_neutts.sh` puts it and its text data in
//! `bin/neutts/`) that is loaded when it is first needed, so the app also runs without it.
//! Plain text goes in: the library reads out numbers, dates and symbols itself. Usage
//! reporting is compiled out of our build, and also turned off here.

use std::{
    ffi::{c_char, c_int, c_void, CStr, CString},
    path::{Path, PathBuf},
    ptr,
    sync::OnceLock,
};

use sarphat_core::models::{download, ModelSpec};

use crate::engine::{CancelToken, Engine, EngineError, EngineOptions, Result, Voice};

const LIBRARY: &str = if cfg!(windows) {
    "neutts.dll"
} else if cfg!(target_os = "macos") {
    "libneutts.dylib"
} else {
    "libneutts.so"
};
const BACKBONE: &str = "neutts-backbone-q8_0.gguf";
const DECODER: &str = "neutts-decoder-q8_0.gguf";
const LANGUAGE: &CStr = c"en";

/// What each voice's recording says. The model needs it, word for word, to speak in that voice.
const TRANSCRIPTS: [(&str, &CStr); 2] = [
    ("nora", c"The cell is the basic unit of all living things, and all organisms are"),
    ("arthur", c"People look, but no one ever finds it."),
];

// ---- neutts.h -------------------------------------------------------------

const NEUTTS_OK: c_int = 0;
const NEUTTS_NEURAL_ENGINE_OFF: c_int = 2;

#[repr(C)]
struct Options {
    n_threads: c_int,
    data_dir: *const c_char,
    neural_engine: c_int,
    telemetry: c_int,
    reserved: [c_int; 4],
}

type AudioCallback = unsafe extern "C" fn(*const f32, usize, *mut c_void) -> c_int;

/// The runtime's functions that the app uses. The library stays loaded for the app's lifetime.
pub struct Library {
    data_dir: CString,
    options_default: unsafe extern "C" fn() -> Options,
    last_error: unsafe extern "C" fn() -> *const c_char,
    model_open: unsafe extern "C" fn(*const c_char, *const c_char, *const Options, *mut *mut c_void) -> c_int,
    model_close: unsafe extern "C" fn(*mut c_void),
    voice_open:
        unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char, *const c_char, *mut *mut c_void) -> c_int,
    voice_close: unsafe extern "C" fn(*mut c_void),
    #[allow(clippy::type_complexity)]
    synthesize_stream: unsafe extern "C" fn(
        *mut c_void,
        *const c_void,
        *const c_char,
        *const c_char,
        u64,
        AudioCallback,
        *mut c_void,
        *mut *mut c_void,
    ) -> c_int,
}

impl Library {
    fn open(path: &Path) -> std::result::Result<Self, String> {
        let data = path.with_file_name("neutts-data");
        if !data.join("base").is_dir() {
            return Err(format!("The NeuTTS text data is missing ({}).", data.display()));
        }
        let data_dir = c_path(&data)?;
        let fail = |e: libloading::Error| format!("The NeuTTS runtime could not be loaded: {e}");
        // SAFETY: our own build of the library (scripts/build_neutts.sh, pinned to a commit); the
        // types above are those of its neutts.h. It is leaked, so the functions stay valid.
        unsafe {
            let lib: &'static libloading::Library = Box::leak(Box::new(libloading::Library::new(path).map_err(fail)?));
            macro_rules! get {
                ($name:literal) => {
                    *lib.get(concat!($name, "\0").as_bytes()).map_err(fail)?
                };
            }
            Ok(Self {
                data_dir,
                options_default: get!("neutts_options_default"),
                last_error: get!("neutts_last_error"),
                model_open: get!("neutts_model_open"),
                model_close: get!("neutts_model_close"),
                voice_open: get!("neutts_voice_open"),
                voice_close: get!("neutts_voice_close"),
                synthesize_stream: get!("neutts_synthesize_stream"),
            })
        }
    }

    /// The last failure on this thread.
    fn error(&self) -> String {
        // SAFETY: a NUL-terminated string that stays valid until this thread's next call.
        unsafe {
            let p = (self.last_error)();
            if p.is_null() {
                String::new()
            } else {
                CStr::from_ptr(p).to_string_lossy().into_owned()
            }
        }
    }
}

/// Paths are UTF-8 on every platform (neutts.cpp sets that up on Windows).
fn c_path(p: &Path) -> std::result::Result<CString, String> {
    CString::new(p.to_string_lossy().as_bytes()).map_err(|e| e.to_string())
}

/// The override (`SARPHAT_NEUTTS`, the library file), next to the executable (`bin/neutts/`, and
/// the macOS bundle's Resources), or the repo's `bin/neutts/` when run from its `target/`. Not
/// the working directory, PATH or other folders: this is code loaded into the app.
fn find_library() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("SARPHAT_NEUTTS").filter(|p| !p.is_empty()) {
        return Some(PathBuf::from(p));
    }
    let exe = std::env::current_exe().ok()?;
    let exe = exe.canonicalize().unwrap_or(exe);
    let dir = exe.parent()?;
    let repo = dir.ancestors().find(|d| d.ends_with("target")).and_then(Path::parent);
    [Some(dir.join("bin")), Some(dir.join("../Resources/bin")), repo.map(|r| r.join("bin"))]
        .into_iter()
        .flatten()
        .map(|bin| bin.join("neutts").join(LIBRARY))
        .find(|p| p.is_file())
}

/// The runtime, loaded once; why not, when it can't be.
pub fn library() -> std::result::Result<&'static Library, String> {
    static LIB: OnceLock<std::result::Result<Library, String>> = OnceLock::new();
    LIB.get_or_init(|| match find_library() {
        Some(p) => Library::open(&p),
        None => Err("The NeuTTS runtime is not installed (scripts/build_neutts.sh).".into()),
    })
    .as_ref()
    .map_err(Clone::clone)
}

// ---- text -----------------------------------------------------------------

fn is_myanmar(c: char) -> bool {
    matches!(c, '\u{1000}'..='\u{109F}' | '\u{A9E0}'..='\u{A9FF}' | '\u{AA60}'..='\u{AA7F}')
}

fn is_latin(c: char) -> bool {
    c.is_alphabetic() && c < '\u{250}'
}

/// How much of a text an English voice can read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnglishText {
    None,
    /// More Burmese than English.
    Some,
    Mostly,
}

pub fn english_in<'a>(texts: impl IntoIterator<Item = &'a str>) -> EnglishText {
    let (mut latin, mut myanmar) = (0usize, 0usize);
    for c in texts.into_iter().flat_map(str::chars) {
        latin += is_latin(c) as usize;
        myanmar += is_myanmar(c) as usize;
    }
    match latin {
        0 => EnglishText::None,
        n if n < myanmar => EnglishText::Some,
        _ => EnglishText::Mostly,
    }
}

/// The text without Burmese, which the English voices can't say; `None` when nothing is left to say.
fn speakable(text: &str) -> Option<String> {
    let text: String = text.chars().map(|c| if is_myanmar(c) || c == '\0' { ' ' } else { c }).collect();
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    text.chars().any(|c| is_latin(c) || c.is_ascii_digit()).then_some(text)
}

// ---- engine ---------------------------------------------------------------

/// An open model and the voice in use. Calls on one model run one at a time (`&mut self`).
struct Model {
    lib: &'static Library,
    model: *mut c_void,
    voice: *mut c_void,
    voice_id: String,
}

// SAFETY: the runtime's objects aren't tied to a thread; only one thread uses them at a time.
unsafe impl Send for Model {}

impl Model {
    fn close_voice(&mut self) {
        if !self.voice.is_null() {
            // SAFETY: an open voice of this model, closed once.
            unsafe { (self.lib.voice_close)(self.voice) };
            self.voice = ptr::null_mut();
            self.voice_id.clear();
        }
    }
}

impl Drop for Model {
    fn drop(&mut self) {
        // A model's voices close before the model.
        self.close_voice();
        // SAFETY: an open model, closed once.
        unsafe { (self.lib.model_close)(self.model) };
    }
}

/// Collects audio as it is made, so a cancelled segment stops early.
struct Output<'a> {
    samples: Vec<f32>,
    cancel: &'a CancelToken,
}

unsafe extern "C" fn on_audio(samples: *const f32, n: usize, user: *mut c_void) -> c_int {
    // SAFETY: `user` is the Output that `synthesize` passes and keeps alive during the call.
    let out = unsafe { &mut *(user as *mut Output) };
    if out.cancel.is_cancelled() {
        return 0;
    }
    if n > 0 && !samples.is_null() {
        // SAFETY: the library gives `n` samples, valid during this call.
        out.samples.extend_from_slice(unsafe { std::slice::from_raw_parts(samples, n) });
    }
    1
}

pub struct NeuttsEngine {
    spec: &'static ModelSpec,
    /// 0: the library chooses for this computer.
    threads: usize,
    seed: u64,
    model: Option<Model>,
}

impl NeuttsEngine {
    pub fn new(spec: &'static ModelSpec, options: &EngineOptions) -> Self {
        Self {
            spec,
            threads: options.threads.unwrap_or(0),
            // A fixed seed: the same sentence sounds the same when it is played again.
            seed: options.seed.and_then(|s| u64::try_from(s).ok()).unwrap_or(0),
            model: None,
        }
    }

    fn root(&self) -> PathBuf {
        download::backend_dir(self.spec.id, "neutts")
    }

    fn open_voice(&mut self, voice_id: &str) -> Result<&mut Model> {
        let path = self.root().join(format!("{voice_id}.mtv"));
        let model = self.model.as_mut().ok_or_else(|| EngineError::failed("NeuTTS is not loaded."))?;
        if model.voice.is_null() || model.voice_id != voice_id {
            let (_, transcript) = TRANSCRIPTS
                .iter()
                .find(|(id, _)| *id == voice_id)
                .ok_or_else(|| EngineError::failed(format!("NeuTTS has no voice {voice_id:?}.")))?;
            model.close_voice();
            let path = c_path(&path).map_err(EngineError::Failed)?;
            let mut voice = ptr::null_mut();
            // SAFETY: an open model and NUL-terminated strings.
            let status = unsafe {
                (model.lib.voice_open)(model.model, path.as_ptr(), transcript.as_ptr(), LANGUAGE.as_ptr(), &mut voice)
            };
            if status != NEUTTS_OK || voice.is_null() {
                return Err(EngineError::failed(format!("NeuTTS voice {voice_id}: {}", model.lib.error())));
            }
            model.voice = voice;
            model.voice_id = voice_id.to_string();
        }
        Ok(model)
    }
}

impl Engine for NeuttsEngine {
    fn spec(&self) -> &'static ModelSpec {
        self.spec
    }

    fn backend(&self) -> &'static str {
        "neutts"
    }

    fn load(&mut self, progress: &mut dyn FnMut(&str)) -> Result<()> {
        if self.model.is_some() {
            return Ok(());
        }
        if !download::is_installed(self.spec, "neutts", None) {
            return Err(EngineError::failed(format!("{} is not downloaded yet.", self.spec.display_name)));
        }
        let lib = library().map_err(EngineError::Failed)?;
        let path = |name: &str| c_path(&self.root().join(name)).map_err(EngineError::Failed);
        let (backbone, decoder) = (path(BACKBONE)?, path(DECODER)?);
        let mut model = ptr::null_mut();
        // SAFETY: the options come from the library, and every string outlives the call.
        let status = unsafe {
            let mut options = (lib.options_default)();
            options.n_threads = self.threads as c_int;
            options.data_dir = lib.data_dir.as_ptr();
            options.neural_engine = NEUTTS_NEURAL_ENGINE_OFF;
            options.telemetry = 0;
            (lib.model_open)(backbone.as_ptr(), decoder.as_ptr(), &options, &mut model)
        };
        if status != NEUTTS_OK || model.is_null() {
            return Err(EngineError::failed(format!("NeuTTS could not start: {}", lib.error())));
        }
        self.model = Some(Model { lib, model, voice: ptr::null_mut(), voice_id: String::new() });
        progress("NeuTTS Mini ready");
        Ok(())
    }

    fn voices(&self) -> Vec<Voice> {
        let root = self.root();
        self.spec.presets.iter().filter(|p| root.join(p.file).exists()).map(|p| Voice::preset(p.id, p.name)).collect()
    }

    fn synthesize(&mut self, text: &str, voice: &Voice, cancel: &CancelToken) -> Result<Vec<f32>> {
        self.load(&mut |_| {})?;
        cancel.check()?;
        let Some(text) = speakable(text) else { return Ok(Vec::new()) };
        let text = CString::new(text).map_err(EngineError::failed)?;
        let seed = self.seed;
        let m = self.open_voice(&voice.id)?;
        let mut out = Output { samples: Vec::new(), cancel };
        // SAFETY: an open model and its voice; `out` outlives the call, which runs on this thread.
        let status = unsafe {
            (m.lib.synthesize_stream)(
                m.model,
                m.voice,
                text.as_ptr(),
                LANGUAGE.as_ptr(),
                seed,
                on_audio,
                &mut out as *mut Output as *mut c_void,
                ptr::null_mut(),
            )
        };
        cancel.check()?;
        if status != NEUTTS_OK {
            return Err(EngineError::failed(format!("NeuTTS could not read this part: {}", m.lib.error())));
        }
        let mut samples = out.samples;
        if samples.is_empty() || !samples.iter().all(|s| s.is_finite()) {
            return Err(EngineError::failed("NeuTTS produced invalid audio."));
        }
        samples.iter_mut().for_each(|s| *s = s.clamp(-1.0, 1.0));
        Ok(samples)
    }

    fn close(&mut self) {
        self.model = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_english_is_spoken() {
        assert_eq!(speakable("Hello,  world."), Some("Hello, world.".into()));
        assert_eq!(speakable("ကျွန်တော် NLD အကြောင်း"), Some("NLD".into()));
        assert_eq!(speakable("မင်္ဂလာပါ။ ၂၀၂၄"), None);
        assert_eq!(speakable("— … —"), None);
    }

    #[test]
    fn english_share() {
        assert_eq!(english_in(["မင်္ဂလာပါ။", "၂၀၂၄ 2024"]), EnglishText::None);
        assert_eq!(english_in(["မင်္ဂလာပါ။", "NLD"]), EnglishText::Some);
        assert_eq!(english_in(["Chapter one.", "ပါ"]), EnglishText::Mostly);
    }
}
