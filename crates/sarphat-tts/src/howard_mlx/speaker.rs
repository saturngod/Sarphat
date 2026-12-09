//! ECAPA-TDNN speaker encoder: a reference clip → one x-vector that tells the
//! talker whose voice to use. NLC layout ([batch, time, channels]).

use mlx_rs::ops;
use mlx_rs::Array;
use serde_json::Value;

use super::nn::{concat, Conv, Weights, R};

/// Reflect-pad the time axis (no edge repeat), as torch's "reflect".
fn reflect_pad(x: &Array, pad: i32) -> R<Array> {
    let t = x.dim(1);
    let pad = pad.min(t - 1);
    if pad <= 0 {
        return Ok(x.clone());
    }
    let left: Vec<i32> = (1..=pad).rev().collect();
    let right: Vec<i32> = (t - 1 - pad..t - 1).rev().collect();
    let l = x.take_axis(Array::from_slice(&left, &[pad]), 1)?;
    let r = x.take_axis(Array::from_slice(&right, &[pad]), 1)?;
    concat(&[&l, x, &r], 1)
}

struct Tdnn {
    conv: Conv,
    dilation: i32,
}

impl Tdnn {
    fn load(w: &Weights, p: &str, dilation: i32) -> R<Self> {
        Ok(Self { conv: w.conv(&format!("{p}.conv"))?, dilation })
    }

    fn fwd(&self, x: &Array) -> R<Array> {
        let pad = (self.conv.kernel() - 1) * self.dilation / 2;
        mlx_rs::nn::relu(self.conv.fwd(&reflect_pad(x, pad)?, self.dilation, 1)?)
    }
}

struct SeRes2Net {
    tdnn1: Tdnn,
    res2net: Vec<Tdnn>,
    tdnn2: Tdnn,
    se1: Conv,
    se2: Conv,
}

impl SeRes2Net {
    fn fwd(&self, x: &Array) -> R<Array> {
        let h = self.tdnn1.fwd(x)?;
        // Res2Net: split channels into `scale` parts; each part after the first
        // goes through its own TDNN, fed with the previous part's output.
        let parts = h.split_equal(self.res2net.len() as i32 + 1, -1)?;
        let mut outs = vec![parts[0].clone()];
        let mut prev: Option<Array> = None;
        for (i, part) in parts.iter().enumerate().skip(1) {
            let input = match &prev {
                Some(p) if i > 1 => part.add(p)?,
                _ => part.clone(),
            };
            let y = self.res2net[i - 1].fwd(&input)?;
            outs.push(y.clone());
            prev = Some(y);
        }
        let refs: Vec<&Array> = outs.iter().collect();
        let h = self.tdnn2.fwd(&concat(&refs, -1)?)?;
        // Squeeze-and-excitation over time.
        let s = h.mean_axis(1, true)?;
        let s = mlx_rs::nn::relu(self.se1.fwd(&s, 1, 1)?)?;
        let s = ops::sigmoid(self.se2.fwd(&s, 1, 1)?)?;
        h.multiply(&s)?.add(x)
    }
}

pub struct SpeakerEncoder {
    first: Tdnn,
    blocks: Vec<SeRes2Net>,
    mfa: Tdnn,
    asp_tdnn: Tdnn,
    asp_conv: Conv,
    fc: Conv,
    pub sample_rate: u32,
}

impl SpeakerEncoder {
    /// `w`: tensors with the `speaker_encoder.` prefix removed; `cfg`: speaker_encoder_config.
    pub fn load(w: &Weights, cfg: &Value) -> R<Self> {
        let ints = |key: &str, d: &[i32]| -> Vec<i32> {
            cfg.get(key)
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(Value::as_i64).map(|x| x as i32).collect())
                .unwrap_or_else(|| d.to_vec())
        };
        let channels = ints("enc_channels", &[512, 512, 512, 512, 1536]);
        let dilations = ints("enc_dilations", &[1, 2, 3, 4, 1]);
        let scale = cfg.get("enc_res2net_scale").and_then(Value::as_i64).unwrap_or(8) as usize;
        let n = channels.len();
        let blocks = (1..n - 1)
            .map(|i| {
                let p = format!("blocks.{i}");
                Ok(SeRes2Net {
                    tdnn1: Tdnn::load(w, &format!("{p}.tdnn1"), 1)?,
                    res2net: (0..scale - 1)
                        .map(|j| Tdnn::load(w, &format!("{p}.res2net_block.blocks.{j}"), dilations[i]))
                        .collect::<R<_>>()?,
                    tdnn2: Tdnn::load(w, &format!("{p}.tdnn2"), 1)?,
                    se1: w.conv(&format!("{p}.se_block.conv1"))?,
                    se2: w.conv(&format!("{p}.se_block.conv2"))?,
                })
            })
            .collect::<R<Vec<_>>>()?;
        Ok(Self {
            first: Tdnn::load(w, "blocks.0", dilations[0])?,
            blocks,
            mfa: Tdnn::load(w, "mfa", dilations[n - 1])?,
            asp_tdnn: Tdnn::load(w, "asp.tdnn", 1)?,
            asp_conv: w.conv("asp.conv")?,
            fc: w.conv("fc")?,
            sample_rate: cfg.get("sample_rate").and_then(Value::as_u64).unwrap_or(24000) as u32,
        })
    }

    /// Mono samples at `sample_rate` → x-vector [enc_dim] (float32).
    pub fn embed(&self, samples: &[f32]) -> R<Array> {
        let dtype = self.fc.w.dtype();
        let mel = log_mel(samples, self.sample_rate)?.as_dtype(dtype)?; // [1, frames, 128]
        let mut h = self.first.fwd(&mel)?;
        let mut hidden = Vec::new();
        for b in &self.blocks {
            h = b.fwd(&h)?;
            hidden.push(h.clone());
        }
        let refs: Vec<&Array> = hidden.iter().collect();
        let h = self.mfa.fwd(&concat(&refs, -1)?)?;
        // Attentive statistics pooling.
        let eps = Array::from_f32(1e-12);
        let mean = h.mean_axis(1, true)?;
        let std = h.subtract(&mean)?.square()?.mean_axis(1, true)?.add(&eps)?.sqrt()?;
        let t = h.dim(1);
        let shape = [1, t, h.dim(2)];
        let a = concat(&[&h, &ops::broadcast_to(&mean, &shape)?, &ops::broadcast_to(&std, &shape)?], -1)?;
        let a = ops::tanh(self.asp_tdnn.fwd(&a)?)?;
        let a = ops::softmax_axis(self.asp_conv.fwd(&a, 1, 1)?, 1, None)?;
        let mu = a.multiply(&h)?.sum_axis(1, true)?;
        let var = a.multiply(&h.subtract(&mu)?.square()?)?.sum_axis(1, true)?;
        let sd = ops::maximum(&var, &eps)?.sqrt()?;
        let pooled = concat(&[&mu, &sd], -1)?; // [1, 1, 2·C]
        self.fc.fwd(&pooled, 1, 1)?.reshape(&[-1])?.as_dtype(mlx_rs::Dtype::Float32)
    }
}

/// Log-mel spectrogram as the speaker encoder was trained on: n_fft 1024, hop 256,
/// 128 Slaney mels up to 12 kHz, reflect padding, magnitude (not power).
fn log_mel(x: &[f32], sr: u32) -> R<Array> {
    const N_FFT: usize = 1024;
    const HOP: usize = 256;
    const N_MELS: usize = 128;
    let pad = (N_FFT - HOP) / 2;
    if x.len() <= pad + 1 {
        return Err(super::nn::err("reference clip is too short"));
    }
    let mut padded = Vec::with_capacity(x.len() + 2 * pad);
    padded.extend((1..=pad).rev().map(|i| x[i]));
    padded.extend_from_slice(x);
    padded.extend((x.len() - 1 - pad..x.len() - 1).rev().map(|i| x[i]));
    let frames = 1 + (padded.len() - N_FFT) / HOP;
    let window: Vec<f32> = (0..N_FFT)
        .map(|n| 0.5 * (1.0 - (2.0 * std::f32::consts::PI * n as f32 / (N_FFT - 1) as f32).cos()))
        .collect();
    let mut buf = Vec::with_capacity(frames * N_FFT);
    for f in 0..frames {
        buf.extend(padded[f * HOP..f * HOP + N_FFT].iter().zip(&window).map(|(s, w)| s * w));
    }
    let frames_arr = Array::from_slice(&buf, &[frames as i32, N_FFT as i32]);
    let spec = mlx_rs::fft::rfft(&frames_arr, N_FFT as i32, 1)?;
    let mag = spec.abs()?.square()?.add(Array::from_f32(1e-9))?.sqrt()?;
    let filters = Array::from_slice(&mel_filters(sr, N_FFT, N_MELS, 12000.0), &[(N_FFT / 2 + 1) as i32, N_MELS as i32]);
    let mel = ops::matmul(&mag, &filters)?;
    ops::maximum(&mel, Array::from_f32(1e-5))?.log()?.reshape(&[1, frames as i32, N_MELS as i32])
}

/// Slaney-scale, Slaney-normalised triangular filters, [n_fft/2+1, n_mels].
fn mel_filters(sr: u32, n_fft: usize, n_mels: usize, f_max: f32) -> Vec<f32> {
    let f_sp = 200.0 / 3.0;
    let min_log_hz = 1000.0f32;
    let min_log_mel = min_log_hz / f_sp;
    let log_step = 6.4f32.ln() / 27.0;
    let hz_to_mel = |f: f32| if f < min_log_hz { f / f_sp } else { min_log_mel + (f / min_log_hz).ln() / log_step };
    let mel_to_hz = |m: f32| if m < min_log_mel { f_sp * m } else { min_log_hz * (log_step * (m - min_log_mel)).exp() };
    let n_freqs = n_fft / 2 + 1;
    let (m_min, m_max) = (hz_to_mel(0.0), hz_to_mel(f_max));
    let f_pts: Vec<f32> =
        (0..n_mels + 2).map(|i| mel_to_hz(m_min + i as f32 * (m_max - m_min) / (n_mels + 1) as f32)).collect();
    let mut out = vec![0f32; n_freqs * n_mels];
    for i in 0..n_freqs {
        let f = i as f32 * sr as f32 / n_fft as f32;
        for j in 0..n_mels {
            let (lo, c, hi) = (f_pts[j], f_pts[j + 1], f_pts[j + 2]);
            let v = if f >= lo && f < c {
                (f - lo) / (c - lo)
            } else if f >= c && f <= hi {
                (hi - f) / (hi - c)
            } else {
                0.0
            };
            out[i * n_mels + j] = v * 2.0 / (hi - lo);
        }
    }
    out
}
