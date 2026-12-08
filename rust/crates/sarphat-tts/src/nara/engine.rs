//! Nara Mini v1 on ONNX Runtime (CPU), Burmese-only: port of `nara_onnx.py`.
//! Per piece: `verbalize` → names / Latin (`to_phonemes`) → vocab ids →
//! encoder (durations, prosody, text) → length regulation → INT8 decoder.

use std::{collections::HashMap, path::PathBuf, sync::OnceLock};

use ort::{
    session::{
        builder::{AutoDevicePolicy, GraphOptimizationLevel},
        Session,
    },
    value::Tensor,
};
use sarphat_core::models::{download, ModelSpec};

use super::{
    frontend::{to_phonemes, verbalize, EnglishWords},
    split_speech,
};
use crate::engine::{CancelToken, Engine, EngineError, EngineOptions, Result, Voice};

pub const MAX_TOKENS: usize = 508;
/// Silence Nara inserts between pieces of one segment (0.2 s).
pub const PIECE_GAP: usize = 4800;
const SPEECH_LIMIT: usize = 200;

fn ort_err(e: impl std::fmt::Display) -> EngineError {
    EngineError::failed(format!("ONNX Runtime: {e}"))
}

pub(crate) fn environment() -> Result<&'static ort::environment::Environment> {
    static ENV: OnceLock<std::result::Result<ort::environment::Environment, String>> = OnceLock::new();
    ENV.get_or_init(|| ort::init().with_name("sarphat").build().map_err(|e| e.to_string()))
        .as_ref()
        .map_err(|e| EngineError::failed(format!("ONNX Runtime failed to start: {e}")))
}

struct VoiceModel {
    id: String,
    encoder: Session,
    decoder: Session,
    vocab: HashMap<char, i64>,
    centers: Vec<f64>,
    styles: Vec<Vec<f32>>,
}

#[derive(serde::Deserialize)]
struct VoiceMeta {
    vocab: HashMap<String, i64>,
    centers: Vec<f64>,
    styles: Vec<Vec<f32>>,
}

pub struct NaraEngine {
    spec: &'static ModelSpec,
    threads: usize,
    english_words: EnglishWords,
    pub normalize_numbers: bool,
    loaded: bool,
    /// Only the active voice's sessions stay loaded.
    voice: Option<VoiceModel>,
}

impl NaraEngine {
    pub fn new(spec: &'static ModelSpec, options: &EngineOptions) -> Self {
        let cores = std::thread::available_parallelism().map_or(4, |n| n.get());
        Self {
            spec,
            threads: options.threads.unwrap_or(cores.clamp(1, 4)),
            english_words: options.english_words,
            normalize_numbers: true,
            loaded: false,
            voice: None,
        }
    }

    pub fn voice_dir(&self, voice_id: &str) -> PathBuf {
        download::backend_dir(self.spec.id, "onnx").join("onnx").join(voice_id)
    }

    pub fn installed_voice_ids(&self) -> Vec<&'static str> {
        download::installed_groups(self.spec, "onnx")
    }

    fn session(&self, path: PathBuf) -> Result<Session> {
        Session::builder(environment()?)
            .map_err(ort_err)?
            // ort's default (MaxEfficiency) registers CoreML on macOS: slower to load and
            // run for this INT8 model, and its numerics differ from the Python app's CPU runs.
            .with_auto_device(AutoDevicePolicy::PreferCPU)
            .map_err(ort_err)?
            .with_optimization_level(GraphOptimizationLevel::All)
            .map_err(ort_err)?
            .with_intra_threads(self.threads)
            .map_err(ort_err)?
            .with_inter_threads(1)
            .map_err(ort_err)?
            .commit_from_file(&path)
            .map_err(|e| EngineError::failed(format!("Could not load {}: {e}", path.display())))
    }

    fn voice_model(&mut self, voice_id: &str) -> Result<&mut VoiceModel> {
        if self.voice.as_ref().is_none_or(|v| v.id != voice_id) {
            self.voice = None;
            let folder = self.voice_dir(voice_id);
            if !folder.join("encoder.onnx").exists() {
                return Err(EngineError::failed(format!("The Nara voice {voice_id:?} is not downloaded.")));
            }
            let meta: VoiceMeta = serde_json::from_slice(
                &std::fs::read(folder.join("voice.json"))
                    .map_err(|e| EngineError::failed(format!("voice.json: {e}")))?,
            )
            .map_err(|e| EngineError::failed(format!("voice.json: {e}")))?;
            let vocab = meta
                .vocab
                .into_iter()
                .filter_map(|(k, v)| {
                    let mut cs = k.chars();
                    match (cs.next(), cs.next()) {
                        (Some(c), None) => Some((c, v)),
                        _ => None, // the model's vocab is per character; tokens_for looks up characters
                    }
                })
                .collect();
            self.voice = Some(VoiceModel {
                id: voice_id.to_string(),
                encoder: self.session(folder.join("encoder.onnx"))?,
                decoder: self.session(folder.join("decoder.onnx"))?,
                vocab,
                centers: meta.centers,
                styles: meta.styles,
            });
        }
        Ok(self.voice.as_mut().unwrap())
    }

    /// Phoneme ids for one piece of text.
    pub fn tokens_for(&self, text: &str, vocab: &HashMap<char, i64>) -> Vec<i64> {
        to_phonemes(text, self.english_words).chars().filter_map(|c| vocab.get(&c).copied()).collect()
    }
}

fn halve_until_fits(tokens: Vec<i64>) -> Vec<Vec<i64>> {
    let mut chunks = vec![tokens];
    while chunks.iter().any(|c| c.len() > MAX_TOKENS) {
        chunks = chunks
            .into_iter()
            .flat_map(|c| {
                if c.len() > MAX_TOKENS {
                    let h = c.len() / 2;
                    vec![c[..h].to_vec(), c[h..].to_vec()]
                } else {
                    vec![c]
                }
            })
            .collect();
    }
    chunks
}

/// `np.repeat(x, durations, axis=2)` for x of shape [1, channels, tokens].
fn regulate(x: &[f32], channels: usize, durations: &[i64], frames: usize) -> Vec<f32> {
    let tokens = durations.len();
    let mut out = Vec::with_capacity(channels * frames);
    for c in 0..channels {
        let row = &x[c * tokens..(c + 1) * tokens];
        for (t, &d) in durations.iter().enumerate() {
            out.extend(std::iter::repeat_n(row[t], d as usize));
        }
    }
    out
}

impl VoiceModel {
    fn run_chunk(&mut self, toks: &[i64]) -> Result<Vec<f32>> {
        // np.argmin: the first closest centre.
        let n = toks.len() as f64;
        let mut index = 0;
        for (i, c) in self.centers.iter().enumerate() {
            if (c - n).abs() < (self.centers[index] - n).abs() {
                index = i;
            }
        }
        let style = self.styles.get(index).ok_or_else(|| EngineError::failed("voice.json has no style"))?.clone();
        let dim = style.len();
        let mut ids = Vec::with_capacity(toks.len() + 2);
        ids.push(0);
        ids.extend_from_slice(toks);
        ids.push(0);
        let len = ids.len();
        let enc_out = self
            .encoder
            .run(ort::inputs![
                "tokens" => Tensor::from_array(([1usize, len], ids)).map_err(ort_err)?,
                "style" => Tensor::from_array(([1usize, dim], style.clone())).map_err(ort_err)?,
            ])
            .map_err(ort_err)?;
        let (_, durations) = enc_out["durations"].try_extract_tensor::<i64>().map_err(ort_err)?;
        let (pshape, prosody) = enc_out["prosody"].try_extract_tensor::<f32>().map_err(ort_err)?;
        let (tshape, text) = enc_out["text"].try_extract_tensor::<f32>().map_err(ort_err)?;
        let durations: Vec<i64> = durations[..len.min(durations.len())].to_vec();
        let total: i64 = durations.iter().sum();
        if durations.iter().any(|&d| d < 1) || !(1..=20000).contains(&total) {
            return Err(EngineError::failed("Nara predicted an invalid duration."));
        }
        let frames = total as usize;
        let (pc, tc) = (pshape[1] as usize, tshape[1] as usize);
        let prosody = regulate(prosody, pc, &durations, frames);
        let text = regulate(text, tc, &durations, frames);
        drop(enc_out);
        let dec_out = self
            .decoder
            .run(ort::inputs![
                "prosody" => Tensor::from_array(([1usize, pc, frames], prosody)).map_err(ort_err)?,
                "text" => Tensor::from_array(([1usize, tc, frames], text)).map_err(ort_err)?,
                "style" => Tensor::from_array(([1usize, dim], style)).map_err(ort_err)?,
            ])
            .map_err(ort_err)?;
        let (_, samples) = dec_out[0].try_extract_tensor::<f32>().map_err(ort_err)?;
        if samples.len() < 2400 || !samples.iter().all(|s| s.is_finite()) {
            return Err(EngineError::failed("Nara produced invalid audio."));
        }
        Ok(samples.to_vec())
    }
}

impl Engine for NaraEngine {
    fn spec(&self) -> &'static ModelSpec {
        self.spec
    }

    fn backend(&self) -> &'static str {
        "onnx"
    }

    fn load(&mut self, progress: &mut dyn FnMut(&str)) -> Result<()> {
        if self.installed_voice_ids().is_empty() {
            return Err(EngineError::failed("Nara Mini v1 is not downloaded yet. Download at least one voice."));
        }
        environment()?;
        self.loaded = true;
        progress("Nara Mini ready");
        Ok(())
    }

    fn voices(&self) -> Vec<Voice> {
        let have = self.installed_voice_ids();
        self.spec.presets.iter().filter(|p| have.contains(&p.id)).map(|p| Voice::preset(p.id, p.name)).collect()
    }

    fn synthesize(&mut self, text: &str, voice: &Voice, cancel: &CancelToken) -> Result<Vec<f32>> {
        if !self.loaded {
            self.load(&mut |_| {})?;
        }
        let text = if self.normalize_numbers { verbalize(text) } else { text.to_string() };
        let mode = self.english_words;
        self.voice_model(&voice.id)?;
        let mut audio: Vec<f32> = Vec::new();
        let mut any = false;
        for piece in split_speech(&text, SPEECH_LIMIT) {
            cancel.check()?;
            let vm = self.voice.as_mut().unwrap();
            let tokens: Vec<i64> =
                to_phonemes(&piece, mode).chars().filter_map(|c| vm.vocab.get(&c).copied()).collect();
            if tokens.is_empty() {
                continue; // e.g. only English words in skip mode
            }
            for toks in halve_until_fits(tokens) {
                cancel.check()?;
                let samples = vm.run_chunk(&toks)?;
                if any {
                    audio.resize(audio.len() + PIECE_GAP, 0.0);
                }
                any = true;
                audio.extend(samples);
            }
        }
        audio.iter_mut().for_each(|s| *s = s.clamp(-1.0, 1.0));
        Ok(audio)
    }

    fn close(&mut self) {
        self.voice = None;
        self.loaded = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn halving_and_regulation() {
        let chunks = halve_until_fits((0..1100).collect());
        assert_eq!(chunks.iter().map(Vec::len).collect::<Vec<_>>(), [275, 275, 275, 275]);
        // [1, 2 channels, 3 tokens] repeated by [1, 2, 1]
        assert_eq!(regulate(&[1., 2., 3., 4., 5., 6.], 2, &[1, 2, 1], 4), [1., 2., 2., 3., 4., 5., 5., 6.]);
    }
}
