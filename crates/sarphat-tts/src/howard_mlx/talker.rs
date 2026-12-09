//! The talker (a Qwen3 decoder over text + codec embeddings, predicting the
//! first codebook) and the code predictor (a small decoder that fills in the
//! other codebooks of each 12.5 Hz frame).

use mlx_rs::fast;
use mlx_rs::ops::indexing::IndexOp;
use mlx_rs::Array;
use serde_json::Value;

use super::nn::{embed, KvCache, Linear, RmsNorm, Weights, R};

fn int(v: &Value, key: &str, default: i64) -> i32 {
    v.get(key).and_then(Value::as_i64).unwrap_or(default) as i32
}

fn float(v: &Value, key: &str, default: f64) -> f32 {
    v.get(key).and_then(Value::as_f64).unwrap_or(default) as f32
}

#[derive(Clone)]
pub struct DecoderConfig {
    pub layers: i32,
    pub heads: i32,
    pub kv_heads: i32,
    pub head_dim: i32,
    pub eps: f32,
    pub rope_theta: f32,
}

impl DecoderConfig {
    fn from(v: &Value, layers: i64) -> Self {
        Self {
            layers: int(v, "num_hidden_layers", layers),
            heads: int(v, "num_attention_heads", 16),
            kv_heads: int(v, "num_key_value_heads", 8),
            head_dim: int(v, "head_dim", 128),
            eps: float(v, "rms_norm_eps", 1e-6),
            rope_theta: float(v, "rope_theta", 1_000_000.0),
        }
    }
}

struct Layer {
    q: Linear,
    k: Linear,
    v: Linear,
    o: Linear,
    q_norm: RmsNorm,
    k_norm: RmsNorm,
    gate: Linear,
    up: Linear,
    down: Linear,
    ln1: RmsNorm,
    ln2: RmsNorm,
}

/// A Qwen3 decoder stack (pre-norm, q/k norm, SwiGLU, standard RoPE).
/// The talker's 3-axis MRoPE reduces to this: its three position ids are equal.
pub struct Decoder {
    cfg: DecoderConfig,
    layers: Vec<Layer>,
    norm: RmsNorm,
}

impl Decoder {
    fn load(w: &Weights, p: &str, cfg: DecoderConfig) -> R<Self> {
        let eps = cfg.eps;
        let layers = (0..cfg.layers)
            .map(|i| {
                let l = format!("{p}layers.{i}.");
                Ok(Layer {
                    q: w.linear(&format!("{l}self_attn.q_proj"))?,
                    k: w.linear(&format!("{l}self_attn.k_proj"))?,
                    v: w.linear(&format!("{l}self_attn.v_proj"))?,
                    o: w.linear(&format!("{l}self_attn.o_proj"))?,
                    q_norm: w.rms(&format!("{l}self_attn.q_norm"), eps)?,
                    k_norm: w.rms(&format!("{l}self_attn.k_norm"), eps)?,
                    gate: w.linear(&format!("{l}mlp.gate_proj"))?,
                    up: w.linear(&format!("{l}mlp.up_proj"))?,
                    down: w.linear(&format!("{l}mlp.down_proj"))?,
                    ln1: w.rms(&format!("{l}input_layernorm"), eps)?,
                    ln2: w.rms(&format!("{l}post_attention_layernorm"), eps)?,
                })
            })
            .collect::<R<Vec<_>>>()?;
        Ok(Self { norm: w.rms(&format!("{p}norm"), eps)?, cfg, layers })
    }

    pub fn new_cache(&self) -> Vec<KvCache> {
        self.layers.iter().map(|_| KvCache::default()).collect()
    }

    /// x: [1, t, hidden] → normed hidden states [1, t, hidden].
    pub fn fwd(&self, x: &Array, cache: &mut [KvCache]) -> R<Array> {
        let c = &self.cfg;
        let (b, t) = (x.dim(0), x.dim(1));
        let offset = cache.first().map_or(0, |k| k.offset());
        let scale = 1.0 / (c.head_dim as f32).sqrt();
        let mut h = x.clone();
        for (layer, kv) in self.layers.iter().zip(cache.iter_mut()) {
            let n = layer.ln1.fwd(&h)?;
            let q = layer.q_norm.fwd(&layer.q.fwd(&n)?.reshape(&[b, t, c.heads, c.head_dim])?)?;
            let k = layer.k_norm.fwd(&layer.k.fwd(&n)?.reshape(&[b, t, c.kv_heads, c.head_dim])?)?;
            let v = layer.v.fwd(&n)?.reshape(&[b, t, c.kv_heads, c.head_dim])?;
            let q = q.transpose_axes(&[0, 2, 1, 3])?;
            let k = k.transpose_axes(&[0, 2, 1, 3])?;
            let v = v.transpose_axes(&[0, 2, 1, 3])?;
            let q = fast::rope(&q, c.head_dim, false, c.rope_theta, 1.0, offset, None)?;
            let k = fast::rope(&k, c.head_dim, false, c.rope_theta, 1.0, offset, None)?;
            let (k, v) = kv.update(k, v)?;
            let a = if t > 1 {
                fast::scaled_dot_product_attention(&q, &k, &v, scale, fast::ScaledDotProductAttentionMask::Causal, None)?
            } else {
                fast::scaled_dot_product_attention(&q, &k, &v, scale, None, None)?
            };
            let a = a.transpose_axes(&[0, 2, 1, 3])?.reshape(&[b, t, -1])?;
            h = h.add(&layer.o.fwd(&a)?)?;
            let n = layer.ln2.fwd(&h)?;
            let g = mlx_rs::nn::silu(layer.gate.fwd(&n)?)?;
            h = h.add(&layer.down.fwd(&g.multiply(&layer.up.fwd(&n)?)?)?)?;
        }
        self.norm.fwd(&h)
    }
}

pub struct TalkerConfig {
    pub vocab: i32,
    pub code_groups: i32,
    pub codec_eos: u32,
    pub codec_nothink: u32,
    pub codec_think_bos: u32,
    pub codec_think_eos: u32,
    pub codec_pad: u32,
    pub codec_bos: u32,
}

pub struct Talker {
    pub cfg: TalkerConfig,
    pub model: Decoder,
    codec_embedding: Array,
    text_embedding: Array,
    text_fc1: Linear,
    text_fc2: Linear,
    codec_head: Linear,
    // code predictor
    cp_proj: Option<Linear>,
    pub cp: Decoder,
    cp_embedding: Vec<Array>,
    cp_head: Vec<Linear>,
}

impl Talker {
    /// `w`: the checkpoint's tensors with the `talker.` prefix removed; `cfg`: config.json's talker_config.
    pub fn load(w: &Weights, cfg: &Value) -> R<Self> {
        let cp_cfg = cfg.get("code_predictor_config").cloned().unwrap_or(Value::Null);
        let groups = int(cfg, "num_code_groups", 16);
        let tc = TalkerConfig {
            vocab: int(cfg, "vocab_size", 3072),
            code_groups: groups,
            codec_eos: int(cfg, "codec_eos_token_id", 2150) as u32,
            codec_nothink: int(cfg, "codec_nothink_id", 2155) as u32,
            codec_think_bos: int(cfg, "codec_think_bos_id", 2156) as u32,
            codec_think_eos: int(cfg, "codec_think_eos_id", 2157) as u32,
            codec_pad: int(cfg, "codec_pad_id", 2148) as u32,
            codec_bos: int(cfg, "codec_bos_id", 2149) as u32,
        };
        let cp_proj = if w.0.contains_key("code_predictor.small_to_mtp_projection.weight") {
            Some(w.linear("code_predictor.small_to_mtp_projection")?)
        } else {
            None
        };
        Ok(Self {
            model: Decoder::load(w, "model.", DecoderConfig::from(cfg, 28))?,
            codec_embedding: w.get("model.codec_embedding.weight")?,
            text_embedding: w.get("model.text_embedding.weight")?,
            text_fc1: w.linear("text_projection.linear_fc1")?,
            text_fc2: w.linear("text_projection.linear_fc2")?,
            codec_head: w.linear("codec_head")?,
            cp_proj,
            cp: Decoder::load(w, "code_predictor.model.", DecoderConfig::from(&cp_cfg, 5))?,
            cp_embedding: (0..groups - 1)
                .map(|i| w.get(&format!("code_predictor.model.codec_embedding.{i}.weight")))
                .collect::<R<_>>()?,
            cp_head: (0..groups - 1).map(|i| w.linear(&format!("code_predictor.lm_head.{i}"))).collect::<R<_>>()?,
            cfg: tc,
        })
    }

    /// Text token ids [1, n] → projected text embeddings [1, n, hidden].
    pub fn text(&self, ids: &Array) -> R<Array> {
        let e = embed(&self.text_embedding, ids)?;
        self.text_fc2.fwd(&mlx_rs::nn::silu(self.text_fc1.fwd(&e)?)?)
    }

    /// Codec ids [1, n] → codec embeddings [1, n, hidden] (first codebook).
    pub fn codec(&self, ids: &Array) -> R<Array> {
        embed(&self.codec_embedding, ids)
    }

    /// Embedding of codebook `g` (1-based: 1..groups-1) for ids [1, n].
    pub fn group_embed(&self, g: usize, ids: &Array) -> R<Array> {
        embed(&self.cp_embedding[g - 1], ids)
    }

    /// One talker pass: (first-codebook logits of the last step [vocab], last hidden [1, 1, hidden]).
    pub fn step(&self, x: &Array, cache: &mut [KvCache]) -> R<(Array, Array)> {
        let h = self.model.fwd(x, cache)?;
        let t = h.dim(1);
        let last = h.index((.., t - 1..t, ..));
        let logits = self.codec_head.fwd(&last)?.reshape(&[-1])?;
        Ok((logits, last))
    }

    /// One code-predictor pass; logits [vocab] of codebook `g` (1-based).
    pub fn predict(&self, x: &Array, g: usize, cache: &mut [KvCache]) -> R<Array> {
        let x = match &self.cp_proj {
            Some(p) => p.fwd(x)?,
            None => x.clone(),
        };
        let h = self.cp.fwd(&x, cache)?;
        let t = h.dim(1);
        self.cp_head[g - 1].fwd(&h.index((.., t - 1..t, ..)))?.reshape(&[-1])
    }
}
