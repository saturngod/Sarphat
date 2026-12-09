//! Decoder of the Qwen3-TTS 12 Hz speech tokenizer: 16 codebooks per frame →
//! 24 kHz audio (1920 samples per frame). NLC layout throughout.

use mlx_rs::fast;
use mlx_rs::ops::{self, indexing::IndexOp};
use mlx_rs::Array;
use serde_json::Value;

use super::nn::{causal_mask, embed, pad_time, time_slice, Conv, Linear, Snake, Weights, R};

fn int(v: &Value, key: &str, default: i64) -> i32 {
    v.get(key).and_then(Value::as_i64).unwrap_or(default) as i32
}

fn ints(v: &Value, key: &str, default: &[i32]) -> Vec<i32> {
    v.get(key)
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_i64).map(|x| x as i32).collect())
        .unwrap_or_else(|| default.to_vec())
}

/// A causal conv: left-pads (kernel-1)·dilation, so output length = input length (stride 1).
struct CausalConv {
    conv: Conv,
    dilation: i32,
    groups: i32,
}

impl CausalConv {
    fn load(w: &Weights, p: &str, dilation: i32, groups: i32) -> R<Self> {
        Ok(Self { conv: w.conv(p)?, dilation, groups })
    }

    fn fwd(&self, x: &Array) -> R<Array> {
        let pad = (self.conv.kernel() - 1) * self.dilation;
        self.conv.fwd(&pad_time(x, pad, 0)?, self.dilation, self.groups)
    }
}

/// Transposed conv (kernel k, stride s) with the right (k - s) samples trimmed.
struct CausalConvT {
    conv: Conv,
    stride: i32,
}

impl CausalConvT {
    fn fwd(&self, x: &Array) -> R<Array> {
        let y = self.conv.fwd_t(x, self.stride)?;
        let trim = self.conv.kernel() - self.stride;
        Ok(if trim > 0 { time_slice(&y, 0, y.dim(1) - trim) } else { y })
    }
}

struct ConvNeXt {
    dw: CausalConv,
    norm_w: Array,
    norm_b: Array,
    pw1: Linear,
    pw2: Linear,
    gamma: Array,
}

impl ConvNeXt {
    fn load(w: &Weights, p: &str, dim: i32) -> R<Self> {
        Ok(Self {
            dw: CausalConv::load(w, &format!("{p}.dwconv.conv"), 1, dim)?,
            norm_w: w.get(&format!("{p}.norm.weight"))?,
            norm_b: w.get(&format!("{p}.norm.bias"))?,
            pw1: w.linear(&format!("{p}.pwconv1"))?,
            pw2: w.linear(&format!("{p}.pwconv2"))?,
            gamma: w.get(&format!("{p}.gamma"))?,
        })
    }

    fn fwd(&self, x: &Array) -> R<Array> {
        let h = self.dw.fwd(x)?;
        let h = fast::layer_norm(&h, &self.norm_w, &self.norm_b, 1e-6)?;
        let h = mlx_rs::nn::gelu(self.pw1.fwd(&h)?)?;
        x.add(&self.pw2.fwd(&h)?.multiply(&self.gamma)?)
    }
}

struct ResidualUnit {
    act1: Snake,
    conv1: CausalConv,
    act2: Snake,
    conv2: CausalConv,
}

impl ResidualUnit {
    fn fwd(&self, x: &Array) -> R<Array> {
        let h = self.conv2.fwd(&self.act2.fwd(&self.conv1.fwd(&self.act1.fwd(x)?)?)?)?;
        x.add(&h)
    }
}

struct Block {
    snake: Snake,
    up: CausalConvT,
    res: Vec<ResidualUnit>,
}

struct TransformerLayer {
    q: Linear,
    k: Linear,
    v: Linear,
    o: Linear,
    gate: Linear,
    up: Linear,
    down: Linear,
    ln1: Array,
    ln2: Array,
    attn_scale: Array,
    mlp_scale: Array,
}

pub struct CodecDecoder {
    eps: f32,
    heads: i32,
    head_dim: i32,
    rope_theta: f32,
    window: i32,
    semantic: usize,
    /// Per quantizer: embedding table [bins, dim].
    codebooks: Vec<Array>,
    first_out: Conv,
    rest_out: Conv,
    pre_conv: CausalConv,
    tf_in: Linear,
    tf_out: Linear,
    tf_norm: Array,
    layers: Vec<TransformerLayer>,
    upsample: Vec<(CausalConvT, ConvNeXt)>,
    init_conv: CausalConv,
    blocks: Vec<Block>,
    out_snake: Snake,
    out_conv: CausalConv,
    pub samples_per_frame: i32,
}

impl CodecDecoder {
    /// `w`: speech_tokenizer tensors; `cfg`: speech_tokenizer/config.json.
    pub fn load(w: &Weights, cfg: &Value) -> R<Self> {
        let d = cfg.get("decoder_config").cloned().unwrap_or(Value::Null);
        let n_q = int(&d, "num_quantizers", 16) as usize;
        let semantic = int(&d, "num_semantic_quantizers", 1) as usize;
        let latent = int(&d, "latent_dim", 1024);
        let rates = ints(&d, "upsample_rates", &[8, 5, 4, 3]);
        let ratios = ints(&d, "upsampling_ratios", &[2, 2]);
        let layers_n = int(&d, "num_hidden_layers", 8);
        let eps = d.get("rms_norm_eps").and_then(Value::as_f64).unwrap_or(1e-5) as f32;

        // Weights may carry speech_tokenizer./decoder_model. prefixes.
        let strip = |k: &str| {
            let mut k = k;
            loop {
                let before = k;
                for p in ["speech_tokenizer.", "encoder_model.", "decoder_model."] {
                    k = k.strip_prefix(p).unwrap_or(k);
                }
                if k == before {
                    return k.to_string();
                }
            }
        };
        let w = Weights(w.0.iter().map(|(k, v)| (strip(k), v.clone())).collect(), w.1);
        let w = w.sub("decoder.");

        let codebook = |p: &str| -> R<Array> {
            let sum = w.get(&format!("{p}._codebook.embedding_sum"))?;
            let usage = w.get(&format!("{p}._codebook.cluster_usage"))?;
            let usage = ops::maximum(&usage, Array::from_f32(1e-5))?.reshape(&[-1, 1])?;
            sum.divide(&usage)
        };
        let mut codebooks = Vec::with_capacity(n_q);
        for i in 0..n_q {
            let p = if i < semantic {
                format!("quantizer.rvq_first.vq.layers.{i}")
            } else {
                format!("quantizer.rvq_rest.vq.layers.{}", i - semantic)
            };
            codebooks.push(codebook(&p)?);
        }

        let layers = (0..layers_n)
            .map(|i| {
                let l = format!("pre_transformer.layers.{i}.");
                Ok(TransformerLayer {
                    q: w.linear(&format!("{l}self_attn.q_proj"))?,
                    k: w.linear(&format!("{l}self_attn.k_proj"))?,
                    v: w.linear(&format!("{l}self_attn.v_proj"))?,
                    o: w.linear(&format!("{l}self_attn.o_proj"))?,
                    gate: w.linear(&format!("{l}mlp.gate_proj"))?,
                    up: w.linear(&format!("{l}mlp.up_proj"))?,
                    down: w.linear(&format!("{l}mlp.down_proj"))?,
                    ln1: w.get(&format!("{l}input_layernorm.weight"))?,
                    ln2: w.get(&format!("{l}post_attention_layernorm.weight"))?,
                    attn_scale: w.get(&format!("{l}self_attn_layer_scale.scale"))?,
                    mlp_scale: w.get(&format!("{l}mlp_layer_scale.scale"))?,
                })
            })
            .collect::<R<Vec<_>>>()?;

        let upsample = ratios
            .iter()
            .enumerate()
            .map(|(i, &f)| {
                Ok((
                    CausalConvT { conv: w.conv_t(&format!("upsample.{i}.0.conv"))?, stride: f },
                    ConvNeXt::load(&w, &format!("upsample.{i}.1"), latent)?,
                ))
            })
            .collect::<R<Vec<_>>>()?;

        let blocks = rates
            .iter()
            .enumerate()
            .map(|(i, &r)| {
                let p = format!("decoder.{}.block", i + 1);
                let res = [1, 3, 9]
                    .iter()
                    .enumerate()
                    .map(|(j, &dil)| {
                        let u = format!("{p}.{}", j + 2);
                        Ok(ResidualUnit {
                            act1: Snake::load(&w, &format!("{u}.act1"))?,
                            conv1: CausalConv::load(&w, &format!("{u}.conv1.conv"), dil, 1)?,
                            act2: Snake::load(&w, &format!("{u}.act2"))?,
                            conv2: CausalConv::load(&w, &format!("{u}.conv2.conv"), 1, 1)?,
                        })
                    })
                    .collect::<R<Vec<_>>>()?;
                Ok(Block {
                    snake: Snake::load(&w, &format!("{p}.0"))?,
                    up: CausalConvT { conv: w.conv_t(&format!("{p}.1.conv"))?, stride: r },
                    res,
                })
            })
            .collect::<R<Vec<_>>>()?;
        let n = rates.len();

        Ok(Self {
            eps,
            heads: int(&d, "num_attention_heads", 16),
            head_dim: int(&d, "head_dim", 64),
            rope_theta: d.get("rope_theta").and_then(Value::as_f64).unwrap_or(10000.0) as f32,
            window: int(&d, "sliding_window", 72),
            semantic,
            codebooks,
            first_out: w.conv("quantizer.rvq_first.output_proj")?,
            rest_out: w.conv("quantizer.rvq_rest.output_proj")?,
            pre_conv: CausalConv::load(&w, "pre_conv.conv", 1, 1)?,
            tf_in: w.linear("pre_transformer.input_proj")?,
            tf_out: w.linear("pre_transformer.output_proj")?,
            tf_norm: w.get("pre_transformer.norm.weight")?,
            layers,
            upsample,
            init_conv: CausalConv::load(&w, "decoder.0.conv", 1, 1)?,
            blocks,
            out_snake: Snake::load(&w, &format!("decoder.{}", n + 1))?,
            out_conv: CausalConv::load(&w, &format!("decoder.{}.conv", n + 2), 1, 1)?,
            samples_per_frame: rates.iter().chain(ratios.iter()).product(),
        })
    }

    /// codes: [1, time, quantizers] (int32) → audio [1, time · samples_per_frame, 1].
    fn fwd(&self, codes: &Array) -> R<Array> {
        // Residual VQ: sum the codebook rows, then each group's 1×1 output projection.
        let mut first: Option<Array> = None;
        let mut rest: Option<Array> = None;
        for (i, table) in self.codebooks.iter().enumerate() {
            let ids = codes.index((.., .., i as i32));
            let e = embed(table, &ids)?; // [1, t, dim]
            let slot = if i < self.semantic { &mut first } else { &mut rest };
            *slot = Some(match slot.take() {
                Some(acc) => acc.add(&e)?,
                None => e,
            });
        }
        let mut h = self.first_out.fwd(first.as_ref().unwrap(), 1, 1)?;
        if let Some(r) = rest {
            h = h.add(&self.rest_out.fwd(&r, 1, 1)?)?;
        }
        let h = self.pre_conv.fwd(&h)?;
        let h = self.transformer(&h)?;
        let mut h = h;
        for (ct, cn) in &self.upsample {
            h = cn.fwd(&ct.fwd(&h)?)?;
        }
        let mut h = self.init_conv.fwd(&h)?;
        for b in &self.blocks {
            h = b.up.fwd(&b.snake.fwd(&h)?)?;
            for r in &b.res {
                h = r.fwd(&h)?;
            }
        }
        let h = self.out_conv.fwd(&self.out_snake.fwd(&h)?)?;
        ops::clip(&h, (-1.0, 1.0))
    }

    fn transformer(&self, x: &Array) -> R<Array> {
        let (b, t) = (x.dim(0), x.dim(1));
        let mut h = self.tf_in.fwd(x)?;
        let mask = if t > 1 { Some(causal_mask(t, Some(self.window), h.dtype())?) } else { None };
        let scale = 1.0 / (self.head_dim as f32).sqrt();
        for l in &self.layers {
            let n = fast::rms_norm(&h, Some(&l.ln1), self.eps)?;
            let split = |p: &Linear| -> R<Array> {
                p.fwd(&n)?.reshape(&[b, t, self.heads, self.head_dim])?.transpose_axes(&[0, 2, 1, 3])
            };
            let q = fast::rope(&split(&l.q)?, self.head_dim, false, self.rope_theta, 1.0, 0, None)?;
            let k = fast::rope(&split(&l.k)?, self.head_dim, false, self.rope_theta, 1.0, 0, None)?;
            let v = split(&l.v)?;
            let a = match &mask {
                Some(m) => fast::scaled_dot_product_attention(&q, &k, &v, scale, m, None)?,
                None => fast::scaled_dot_product_attention(&q, &k, &v, scale, None, None)?,
            };
            let a = a.transpose_axes(&[0, 2, 1, 3])?.reshape(&[b, t, -1])?;
            h = h.add(&l.o.fwd(&a)?.multiply(&l.attn_scale)?)?;
            let n = fast::rms_norm(&h, Some(&l.ln2), self.eps)?;
            let g = mlx_rs::nn::silu(l.gate.fwd(&n)?)?;
            let m = l.down.fwd(&g.multiply(&l.up.fwd(&n)?)?)?;
            h = h.add(&m.multiply(&l.mlp_scale)?)?;
        }
        let h = fast::rms_norm(&h, Some(&self.tf_norm), self.eps)?;
        self.tf_out.fwd(&h)
    }

    /// Decodes in chunks of `chunk` frames with `context` frames of left context,
    /// so long sentences don't need one huge activation. Returns mono f32 samples.
    pub fn decode(&self, frames: &[Vec<u32>], chunk: usize, context: usize) -> R<Vec<f32>> {
        let groups = frames.first().map_or(0, |f| f.len());
        let mut out = Vec::with_capacity(frames.len() * self.samples_per_frame as usize);
        let mut start = 0;
        while start < frames.len() {
            let end = (start + chunk).min(frames.len());
            let ctx = context.min(start);
            let flat: Vec<i32> = frames[start - ctx..end].iter().flatten().map(|&c| c as i32).collect();
            let codes = Array::from_slice(&flat, &[1, (end - start + ctx) as i32, groups as i32]);
            let wav = self.fwd(&codes)?.as_dtype(mlx_rs::Dtype::Float32)?;
            wav.eval()?;
            let skip = ctx * self.samples_per_frame as usize;
            out.extend_from_slice(&wav.as_slice::<f32>()[skip..]);
            mlx_rs::memory::clear_cache()?;
            start = end;
        }
        Ok(out)
    }
}
