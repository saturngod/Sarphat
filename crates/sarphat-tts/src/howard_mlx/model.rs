//! Howard 0.6B (a Qwen3-TTS base fine-tune) on MLX, in-process: text →
//! codec frames (talker + code predictor) → 24 kHz audio (codec decoder).
//! Voice cloning is x-vector only: the reference clip gives a speaker embedding,
//! no transcript. Port of mlx-audio-swift's Qwen3TTS (generateVoiceDesign with
//! refAudio and no refText).

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use mlx_rs::Array;
use serde_json::Value;

use super::bpe::Bpe;
use super::codec::CodecDecoder;
use super::nn::{concat, ids, Weights, R};
use super::speaker::SpeakerEncoder;
use super::talker::Talker;

/// Sampling, as the app has always used for Howard.
#[derive(Clone, Copy)]
pub struct Sampling {
    pub temperature: f32,
    pub top_p: f32,
    pub repetition_penalty: f32,
    pub max_frames: usize,
}

impl Default for Sampling {
    fn default() -> Self {
        Self { temperature: 0.65, top_p: 0.90, repetition_penalty: 1.05, max_frames: 340 }
    }
}

pub struct Howard {
    talker: Talker,
    speaker: SpeakerEncoder,
    codec: CodecDecoder,
    bpe: Bpe,
    tts_bos: u32,
    tts_eos: u32,
    tts_pad: u32,
    pub sample_rate: u32,
    /// x-vectors by reference clip.
    voices: HashMap<PathBuf, Array>,
}

/// MLX's GPU kernels (mlx.metallib) ship in Sarphat.app/Contents/Resources (or next to
/// the binary in a zip). Without this MLX would look in the folder it was built in.
pub fn use_bundled_shaders() {
    let Ok(exe) = std::env::current_exe() else { return };
    let Some(dir) = exe.parent() else { return };
    let candidates = [
        dir.join("mlx.metallib"),                    // next to the binary (zip, dev)
        dir.join("../Resources/mlx.metallib"),       // Contents/MacOS/Sarphat
        dir.join("../mlx.metallib"),                 // Contents/Resources/bin/sarphat
    ];
    if let Some(p) = candidates.iter().find(|p| p.is_file()) {
        let _ = mlx_rs::metal::set_metallib_path(p.to_string_lossy());
    }
}

/// Whether MLX can run here: it panics (rather than erroring) when its GPU kernels
/// are missing, so try one tiny op once, behind catch_unwind.
pub fn gpu_ready() -> bool {
    static READY: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *READY.get_or_init(|| {
        use_bundled_shaders();
        // Quiet: the expected failure is reported as "unavailable", not as a panic message.
        let hook = std::panic::take_hook();
        std::panic::set_hook(Box::new(|_| {}));
        let ok = std::panic::catch_unwind(|| {
            let a = Array::from_slice(&[1.0f32, 2.0], &[2]);
            let b = a.multiply(&a).ok()?;
            b.eval().ok()?;
            Some(b.as_slice::<f32>()[1] == 4.0)
        })
        .ok()
        .flatten()
        .unwrap_or(false);
        std::panic::set_hook(hook);
        ok
    })
}

fn load_json(path: &Path) -> Result<Value, String> {
    let s = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    serde_json::from_str(&s).map_err(|e| format!("{}: {e}", path.display()))
}

impl Howard {
    /// `dir`: config.json, model.safetensors, tokenizer files and speech_tokenizer/.
    pub fn load(dir: &Path) -> Result<Self, String> {
        if !gpu_ready() {
            return Err("Howard's GPU files (mlx.metallib) are missing from this copy of Sarphat. Please reinstall Sarphat.".into());
        }
        let cfg = load_json(&dir.join("config.json"))?;
        let group_size = cfg
            .get("quantization")
            .and_then(|q| q.get("group_size"))
            .and_then(Value::as_i64)
            .unwrap_or(64) as i32;
        let mut w = Weights::load_dir(dir)?;
        w.1 = group_size;
        let tcfg = cfg.get("talker_config").cloned().unwrap_or(Value::Null);
        let talker = Talker::load(&w.sub("talker."), &tcfg).map_err(|e| format!("talker: {e}"))?;
        let scfg = cfg.get("speaker_encoder_config").cloned().unwrap_or(Value::Null);
        let speaker = SpeakerEncoder::load(&w.sub("speaker_encoder."), &scfg).map_err(|e| format!("speaker encoder: {e}"))?;
        drop(w);
        let st = dir.join("speech_tokenizer");
        let st_cfg = load_json(&st.join("config.json"))?;
        let codec = CodecDecoder::load(&Weights::load_dir(&st)?, &st_cfg).map_err(|e| format!("speech tokenizer: {e}"))?;
        let id = |k: &str, d: u64| cfg.get(k).and_then(Value::as_u64).unwrap_or(d) as u32;
        Ok(Self {
            talker,
            speaker,
            codec,
            bpe: Bpe::load(dir)?,
            tts_bos: id("tts_bos_token_id", 151672),
            tts_eos: id("tts_eos_token_id", 151673),
            tts_pad: id("tts_pad_token_id", 151671),
            sample_rate: cfg.get("sample_rate").and_then(Value::as_u64).unwrap_or(24000) as u32,
            voices: HashMap::new(),
        })
    }

    fn x_vector(&mut self, ref_wav: &Path) -> Result<Array, String> {
        if let Some(v) = self.voices.get(ref_wav) {
            return Ok(v.clone());
        }
        let (samples, rate) = crate::audio::read_wav(ref_wav).map_err(|e| format!("{}: {e}", ref_wav.display()))?;
        let samples = crate::audio::resample_linear(&samples, rate, self.speaker.sample_rate);
        let v = self.speaker.embed(&samples).map_err(|e| format!("speaker encoder: {e}"))?;
        v.eval().map_err(|e| e.to_string())?;
        self.voices.insert(ref_wav.to_path_buf(), v.clone());
        Ok(v)
    }

    /// Text → mono f32 samples at `sample_rate`. `cancelled` is polled every frame.
    pub fn synthesize(
        &mut self,
        text: &str,
        ref_wav: &Path,
        seed: u64,
        s: Sampling,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Option<Vec<f32>>, String> {
        let xvec = self.x_vector(ref_wav)?;
        let frames = self.generate(text, &xvec, seed, s, cancelled).map_err(|e| e.to_string())?;
        let Some(frames) = frames else { return Ok(None) };
        if frames.is_empty() {
            return Ok(Some(vec![]));
        }
        let td = std::time::Instant::now();
        let audio = self.codec.decode(&frames, 100, 25).map_err(|e| format!("codec: {e}"))?;
        if std::env::var_os("SARPHAT_MLX_PROFILE").is_some() {
            eprintln!("[mlx] codec decode {:.2}s", td.elapsed().as_secs_f64());
        }
        Ok(Some(audio))
    }

    /// The talker's prompt (x-vector mode, language auto):
    /// role · [pad…, bos]+[nothink, think_bos, think_eos, spk, pad] · text+codec_pad · eos+codec_pad · pad+codec_bos
    fn prompt(&self, text: &str, xvec: &Array) -> R<Array> {
        let t = &self.talker;
        let c = &t.cfg;
        let chat = format!("<|im_start|>assistant\n{text}<|im_end|>\n<|im_start|>assistant\n");
        let tok = self.bpe.encode(&chat);
        let n = tok.len() as i32;
        let text_embed = t.text(&ids(&tok))?;
        let tts = t.text(&ids(&[self.tts_bos, self.tts_eos, self.tts_pad]))?;
        let (bos, eos, pad) = (slice(&tts, 0, 1), slice(&tts, 1, 2), slice(&tts, 2, 3));

        let prefill = t.codec(&ids(&[c.codec_nothink, c.codec_think_bos, c.codec_think_eos]))?;
        let suffix = t.codec(&ids(&[c.codec_pad, c.codec_bos]))?;
        let spk = xvec.reshape(&[1, 1, -1])?.as_dtype(prefill.dtype())?;
        let codec = concat(&[&prefill, &spk, &suffix], 1)?; // 6 steps
        let k = codec.dim(1);
        let pads = mlx_rs::ops::broadcast_to(&pad, &[1, k - 2, pad.dim(2)])?;
        let head = concat(&[&pads, &bos], 1)?.add(&slice(&codec, 0, k - 1))?;

        let role = slice(&text_embed, 0, 3);
        let body = concat(&[&slice(&text_embed, 3, n - 5), &eos], 1)?.add(&slice(&suffix, 0, 1))?;
        let start = pad.add(&slice(&suffix, 1, 2))?;
        concat(&[&role, &head, &body, &start], 1)
    }

    fn generate(
        &self,
        text: &str,
        xvec: &Array,
        seed: u64,
        s: Sampling,
        cancelled: &dyn Fn() -> bool,
    ) -> R<Option<Vec<Vec<u32>>>> {
        let t = &self.talker;
        let c = &t.cfg;
        let groups = t.cfg.code_groups as usize;
        let max_frames = s.max_frames.min((self.bpe.encode(text).len() * 6).max(75));
        let tts_pad = slice(&t.text(&ids(&[self.tts_pad]))?, 0, 1);
        let eos = c.codec_eos as usize;
        let vocab = c.vocab as usize;
        let mut rng = Rng::new(seed);
        mlx_rs::random::seed(seed)?;

        let mut cache = t.model.new_cache();
        let mut cp_cache = t.cp.new_cache();
        let mut x = self.prompt(text, xvec)?;
        let mut frames: Vec<Vec<u32>> = Vec::new();
        let mut history: Vec<u32> = Vec::new();

        let prof = std::env::var_os("SARPHAT_MLX_PROFILE").is_some();
        let (mut t_talk, mut t_cp, t0) = (0f64, 0f64, std::time::Instant::now());
        for step in 0..max_frames {
            if cancelled() {
                return Ok(None);
            }
            let ts = std::time::Instant::now();
            let (logits, hidden) = t.step(&x, &mut cache)?;
            let mut l = to_vec(&logits)?;
            t_talk += ts.elapsed().as_secs_f64();
            let ts = std::time::Instant::now();
            // Only codec tokens (and EOS) may come out of the first codebook.
            for (i, v) in l.iter_mut().enumerate().skip(vocab - 1024) {
                if i != eos {
                    *v = f32::NEG_INFINITY;
                }
            }
            penalize(&mut l, &history, s.repetition_penalty);
            let first = sample(&l, s.temperature, s.top_p, Some(eos), &mut rng);
            if first as usize == eos {
                break;
            }

            // The other codebooks of this frame.
            for kv in cp_cache.iter_mut() {
                kv.clear();
            }
            let first_ids = ids(&[first]);
            // Sampled on the GPU and kept lazy: one sync per frame, not one per codebook.
            let mut next_embed = t.codec(&first_ids)?;
            let mut cp_in = concat(&[&hidden, &next_embed], 1)?;
            let mut picked = Vec::with_capacity(groups - 1);
            for g in 1..groups {
                let code = sample_gpu(&t.predict(&cp_in, g, &mut cp_cache)?, s.temperature, s.top_p)?;
                let e = t.group_embed(g, &code)?;
                next_embed = next_embed.add(&e)?;
                cp_in = e;
                picked.push(code);
            }
            let picked = mlx_rs::ops::concatenate(&picked, 1)?;
            mlx_rs::transforms::eval([&picked, &next_embed])?;
            let mut codes = vec![first];
            codes.extend(picked.as_slice::<i32>().iter().map(|&c| c as u32));

            t_cp += ts.elapsed().as_secs_f64();
            history.push(first);
            frames.push(codes);
            // Next input: the frame's summed codec embeddings + the text side (padding by now).
            x = tts_pad.add(&next_embed)?;
            if step > 0 && step % 50 == 0 {
                mlx_rs::memory::clear_cache()?;
            }
        }
        if prof {
            eprintln!("[mlx] {} frames in {:.2}s: talker {:.2}s, code predictor {:.2}s", frames.len(), t0.elapsed().as_secs_f64(), t_talk, t_cp);
        }
        Ok(Some(frames))
    }
}

/// x[:, a..b, :]
fn slice(x: &Array, a: i32, b: i32) -> Array {
    super::nn::time_slice(x, a, b)
}

fn to_vec(a: &Array) -> R<Vec<f32>> {
    let a = a.as_dtype(mlx_rs::Dtype::Float32)?;
    a.eval()?;
    Ok(a.as_slice::<f32>().to_vec())
}

/// Temperature + nucleus sampling on the GPU: logits [vocab] → token id [1, 1] (int32), lazy.
fn sample_gpu(logits: &Array, temperature: f32, top_p: f32) -> R<Array> {
    use mlx_rs::ops;
    let l = logits.as_dtype(mlx_rs::Dtype::Float32)?;
    if temperature <= 0.0 {
        return ops::indexing::argmax(&l, None)?.as_dtype(mlx_rs::Dtype::Int32)?.reshape(&[1, 1]);
    }
    // Ascending order; the nucleus is the tail whose cumulative mass passes 1 - top_p.
    let order = ops::argsort_axis(&l, -1)?;
    let sorted = l.take_axis(&order, 0)?;
    let scaled = sorted.divide(Array::from_f32(temperature))?;
    let masked = if top_p > 0.0 && top_p < 1.0 {
        let cum = ops::cumsum(ops::softmax_axis(&sorted, -1, None)?, -1, None, None)?;
        let keep = cum.gt(Array::from_f32(1.0 - top_p))?;
        ops::select(&keep, &scaled, Array::from_f32(f32::NEG_INFINITY))?
    } else {
        scaled
    };
    let pick = mlx_rs::random::categorical(&masked, -1, None, None)?;
    order.take_axis(&pick.reshape(&[1])?, 0)?.as_dtype(mlx_rs::Dtype::Int32)?.reshape(&[1, 1])
}

fn penalize(l: &mut [f32], history: &[u32], penalty: f32) {
    if penalty == 1.0 {
        return;
    }
    let mut seen = std::collections::HashSet::new();
    for &t in history {
        if seen.insert(t) {
            if let Some(v) = l.get_mut(t as usize) {
                *v = if *v < 0.0 { *v * penalty } else { *v / penalty };
            }
        }
    }
}

/// Temperature + nucleus sampling; `keep` (EOS) survives the top-p cut.
fn sample(logits: &[f32], temperature: f32, top_p: f32, keep: Option<usize>, rng: &mut Rng) -> u32 {
    if temperature <= 0.0 {
        return argmax(logits);
    }
    let max = logits.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let mut probs: Vec<(usize, f32)> = logits
        .iter()
        .enumerate()
        .filter(|(_, v)| v.is_finite())
        .map(|(i, &v)| (i, ((v - max) / temperature).exp()))
        .collect();
    if top_p > 0.0 && top_p < 1.0 {
        // Nucleus on the untempered distribution, as mlx-audio does.
        let mut base: Vec<(usize, f32)> =
            logits.iter().enumerate().filter(|(_, v)| v.is_finite()).map(|(i, &v)| (i, (v - max).exp())).collect();
        let z: f32 = base.iter().map(|p| p.1).sum();
        base.sort_by(|a, b| b.1.total_cmp(&a.1));
        let mut cum = 0.0;
        let mut allowed = std::collections::HashSet::new();
        for (i, p) in base {
            if cum >= top_p {
                break;
            }
            cum += p / z;
            allowed.insert(i);
        }
        if let Some(k) = keep {
            allowed.insert(k);
        }
        probs.retain(|(i, _)| allowed.contains(i));
    }
    let total: f32 = probs.iter().map(|p| p.1).sum();
    let mut r = rng.next_f32() * total;
    for (i, p) in &probs {
        r -= p;
        if r <= 0.0 {
            return *i as u32;
        }
    }
    probs.last().map_or(0, |p| p.0 as u32)
}

fn argmax(l: &[f32]) -> u32 {
    l.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)).map_or(0, |(i, _)| i as u32)
}

/// splitmix64: small, seedable, good enough for sampling.
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(seed ^ 0x9E37_79B9_7F4A_7C15)
    }

    fn next_f32(&mut self) -> f32 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^= z >> 31;
        (z >> 40) as f32 / (1u64 << 24) as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn top_p_keeps_the_nucleus_and_eos() {
        let mut rng = Rng::new(1);
        let l = [10.0, 9.0, -5.0, -6.0];
        for _ in 0..200 {
            let s = sample(&l, 1.0, 0.5, Some(3), &mut rng);
            assert!(s == 0 || s == 3, "{s}");
        }
    }

    #[test]
    fn penalty_pushes_logits_down() {
        let mut l = [2.0, -2.0, 1.0];
        penalize(&mut l, &[0, 1, 0], 2.0);
        assert_eq!(l, [1.0, -4.0, 1.0]);
    }
}
