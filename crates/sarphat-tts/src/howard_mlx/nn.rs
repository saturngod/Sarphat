//! Weights and the few layers Howard needs, on top of mlx-rs ops.
//! Activations are NLC ([batch, time, channels]) throughout.

use std::collections::HashMap;
use std::path::Path;

use mlx_rs::error::Exception;
use mlx_rs::fast;
use mlx_rs::ops::{QuantizationMode, QuantizedMatmulOptions};
use mlx_rs::ops::{self, indexing::IndexOp};
use mlx_rs::Array;

pub type R<T> = Result<T, Exception>;

pub fn err(msg: impl Into<String>) -> Exception {
    Exception::custom(msg.into())
}

/// Tensors from every *.safetensors in a folder, by name.
pub struct Weights(pub HashMap<String, Array>, pub i32);

impl Weights {
    pub fn load_dir(dir: &Path) -> Result<Self, String> {
        let mut all = HashMap::new();
        let mut files: Vec<_> = std::fs::read_dir(dir)
            .map_err(|e| format!("{}: {e}", dir.display()))?
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "safetensors"))
            .collect();
        files.sort();
        if files.is_empty() {
            return Err(format!("no .safetensors in {}", dir.display()));
        }
        for f in files {
            let w = Array::load_safetensors(&f).map_err(|e| format!("{}: {e}", f.display()))?;
            all.extend(w);
        }
        Ok(Self(all, 64))
    }

    pub fn get(&self, key: &str) -> R<Array> {
        self.0.get(key).cloned().ok_or_else(|| err(format!("missing weight {key}")))
    }

    pub fn opt(&self, key: &str) -> Option<Array> {
        self.0.get(key).cloned()
    }

    /// Keys starting with `prefix`, with the prefix removed.
    pub fn sub(&self, prefix: &str) -> Weights {
        Weights(
            self.0
                .iter()
                .filter_map(|(k, v)| k.strip_prefix(prefix).map(|r| (r.to_string(), v.clone())))
                .collect(),
            self.1,
        )
    }

    pub fn linear(&self, p: &str) -> R<Linear> {
        let w = self.get(&format!("{p}.weight"))?;
        let b = self.opt(&format!("{p}.bias"));
        let kind = match self.opt(&format!("{p}.scales")) {
            Some(scales) => {
                let biases = self.get(&format!("{p}.biases"))?;
                // Packed u32: in_features = packed · 32 / bits; groups = in / group_size.
                let in_features = scales.dim(1) * self.1;
                let bits = w.dim(1) * 32 / in_features;
                LinearKind::Quantized { w, scales, biases, bits, group_size: self.1 }
            }
            None => LinearKind::Dense(w.t()),
        };
        Ok(Linear { kind, b })
    }

    pub fn rms(&self, p: &str, eps: f32) -> R<RmsNorm> {
        Ok(RmsNorm { w: self.get(&format!("{p}.weight"))?, eps })
    }

    /// A Conv1d weight as MLX wants it, [out, kernel, in/groups], whichever
    /// layout the checkpoint stored (PyTorch keeps [out, in, kernel]).
    pub fn conv(&self, p: &str) -> R<Conv> {
        let w = self.get(&format!("{p}.weight"))?;
        let w = if is_mlx_conv_layout(&w) { w } else { w.transpose_axes(&[0, 2, 1])? };
        Ok(Conv { w, b: self.opt(&format!("{p}.bias")) })
    }

    /// A ConvTranspose1d weight as [out, kernel, in] (PyTorch keeps [in, out, kernel]).
    pub fn conv_t(&self, p: &str) -> R<Conv> {
        let w = self.get(&format!("{p}.weight"))?;
        let w = if is_mlx_conv_layout(&w) { w } else { w.transpose_axes(&[1, 2, 0])? };
        Ok(Conv { w, b: self.opt(&format!("{p}.bias")) })
    }
}

/// mlx-audio's heuristic for "already converted to MLX layout".
fn is_mlx_conv_layout(w: &Array) -> bool {
    if w.ndim() != 3 {
        return false;
    }
    let (d2, d3) = (w.dim(1), w.dim(2));
    if d2 == 1 {
        d3 > 64
    } else if d3 == 1 {
        d2 <= 64
    } else {
        d2 < d3
    }
}

enum LinearKind {
    /// Stored transposed: [in, out].
    Dense(Array),
    /// MLX affine quantization (weight [out, in·bits/32] as u32).
    Quantized { w: Array, scales: Array, biases: Array, bits: i32, group_size: i32 },
}

pub struct Linear {
    kind: LinearKind,
    b: Option<Array>,
}

impl Linear {
    pub fn fwd(&self, x: &Array) -> R<Array> {
        let y = match &self.kind {
            LinearKind::Dense(w) => ops::matmul(x, w)?,
            LinearKind::Quantized { w, scales, biases, bits, group_size } => {
                let opts = QuantizedMatmulOptions {
                    mode: QuantizationMode::Affine,
                    group_size: Some(*group_size),
                    bits: Some(*bits),
                    transpose: true,
                };
                ops::quantized_matmul(x, w, scales, biases, opts).map_err(|e| err(e.to_string()))?
            }
        };
        match &self.b {
            Some(b) => Ok(y.add(b)?),
            None => Ok(y),
        }
    }
}

pub struct RmsNorm {
    w: Array,
    eps: f32,
}

impl RmsNorm {
    pub fn fwd(&self, x: &Array) -> R<Array> {
        fast::rms_norm(x, Some(&self.w), self.eps)
    }
}

pub struct Conv {
    pub w: Array,
    pub b: Option<Array>,
}

impl Conv {
    /// NLC conv1d with no padding (callers pad).
    pub fn fwd(&self, x: &Array, dilation: i32, groups: i32) -> R<Array> {
        let y = ops::conv1d(x, &self.w, 1, 0, dilation, groups)?;
        self.bias(y)
    }

    pub fn fwd_t(&self, x: &Array, stride: i32) -> R<Array> {
        let y = ops::conv_transpose1d(x, &self.w, stride, 0, 1, 0, 1)?;
        self.bias(y)
    }

    fn bias(&self, y: Array) -> R<Array> {
        match &self.b {
            Some(b) => Ok(y.add(b)?),
            None => Ok(y),
        }
    }

    pub fn kernel(&self) -> i32 {
        self.w.dim(1)
    }
}

/// Rows of an embedding table.
pub fn embed(table: &Array, ids: &Array) -> R<Array> {
    table.take_axis(ids, 0)
}

pub fn ids(v: &[u32]) -> Array {
    let v: Vec<i32> = v.iter().map(|&x| x as i32).collect();
    Array::from_slice(&v, &[1, v.len() as i32])
}

/// Zero-pad the time axis of an NLC array.
pub fn pad_time(x: &Array, left: i32, right: i32) -> R<Array> {
    if left == 0 && right == 0 {
        return Ok(x.clone());
    }
    ops::pad(x, &[(0, 0), (left, right), (0, 0)], None, None)
}

/// Slice of the time axis of an NLC array.
pub fn time_slice(x: &Array, start: i32, end: i32) -> Array {
    x.index((.., start..end, ..))
}

pub fn concat(xs: &[&Array], axis: i32) -> R<Array> {
    ops::concatenate(xs, axis)
}

/// Additive causal mask [t, t]; with `window`, each step sees at most `window` steps.
pub fn causal_mask(t: i32, window: Option<i32>, dtype: mlx_rs::Dtype) -> R<Array> {
    let mut v = vec![0f32; (t * t) as usize];
    for i in 0..t {
        for j in 0..t {
            let visible = j <= i && window.is_none_or(|w| i - j < w);
            if !visible {
                v[(i * t + j) as usize] = f32::NEG_INFINITY;
            }
        }
    }
    Array::from_slice(&v, &[t, t]).as_dtype(dtype)
}

/// Grows along the time axis; keys and values are [batch, heads, time, dim].
#[derive(Default)]
pub struct KvCache {
    k: Option<Array>,
    v: Option<Array>,
}

impl KvCache {
    pub fn offset(&self) -> i32 {
        self.k.as_ref().map_or(0, |k| k.dim(2))
    }

    pub fn update(&mut self, k: Array, v: Array) -> R<(Array, Array)> {
        let (k, v) = match (self.k.take(), self.v.take()) {
            (Some(pk), Some(pv)) => (concat(&[&pk, &k], 2)?, concat(&[&pv, &v], 2)?),
            _ => (k, v),
        };
        self.k = Some(k.clone());
        self.v = Some(v.clone());
        Ok((k, v))
    }

    pub fn clear(&mut self) {
        self.k = None;
        self.v = None;
    }
}

/// Snake-beta activation, x + 1/b · sin²(a·x), on NLC.
pub struct Snake {
    a: Array,
    inv_b: Array,
}

impl Snake {
    pub fn load(w: &Weights, p: &str) -> R<Self> {
        let a = w.get(&format!("{p}.alpha"))?.exp()?;
        let b = w.get(&format!("{p}.beta"))?.exp()?;
        let inv_b = Array::from_f32(1.0).divide(&b.add(Array::from_f32(1e-9))?)?;
        Ok(Self { a, inv_b })
    }

    pub fn fwd(&self, x: &Array) -> R<Array> {
        let s = x.multiply(&self.a)?.sin()?;
        x.add(&s.square()?.multiply(&self.inv_b)?)
    }
}
