#!/usr/bin/env python3
"""Export F5-Myanmar-TTS (freococo/F5-Myanmar-TTS) and its Vocos vocoder to ONNX
for the Rust app's `f5-myanmar` engine (rust/crates/sarphat-tts/src/f5.rs).

The app has no PyTorch, so F5 is split into four graphs and the flow-matching
loop (Euler steps, sway sampling, classifier-free guidance mix) runs in Rust:

  mel.onnx    wave [1, S] (24 kHz)            -> log-mel [1, N, 100]
  prep.onnx   text [1, N] i64, cond [1, N, 100] -> ctx [2, N, 1024]  (cond / uncond)
  step.onnx   x [1, N, 100], ctx, t [1], cfg [1] -> flow [1, N, 100]
  vocos.onnx  mel [1, N, 100]                 -> wave [1, (N-1)*256]

STFT / iSTFT are written as convolutions with DFT bases so every graph uses
plain ONNX ops. Run once, then upload the output folder to the model repo
the catalog points at (rust/crates/sarphat-core/src/models/catalog.rs):

  uv run --python 3.12 --with torch --with torchaudio --with onnx --with onnxruntime \
      --with vocos --with x_transformers --with einops --with torchdiffeq \
      --with safetensors --with huggingface_hub --with soundfile \
      scripts/export_f5_onnx.py OUT_DIR
  (f5-tts itself: `uv pip install --no-deps f5-tts` in that environment)
"""

import json
import math
import shutil
import sys
from pathlib import Path

import numpy as np
import torch
import torch.nn.functional as F
from torch import nn

REPO = "freococo/F5-Myanmar-TTS"
REVISION = "f6365609e33412c833382c3481653e0b0ca0c43b"
VOCOS = "charactr/vocos-mel-24khz"
REF_TEXT = "အပြင် မသွားရလို့ စိတ်ညစ်နေပါတယ် မိုးတွေ တအား ရွာနေပါတယ်"
N_FFT, HOP, N_MELS, SR = 1024, 256, 100, 24000
OPSET = 17


def dft_bases(n_fft):
    n = torch.arange(n_fft, dtype=torch.float64)
    k = torch.arange(n_fft // 2 + 1, dtype=torch.float64)
    ang = 2 * math.pi * k[:, None] * n[None, :] / n_fft
    return torch.cos(ang), torch.sin(ang)  # [K, n_fft]


class Mel(nn.Module):
    """torchaudio MelSpectrogram(power=1, center=True, reflect pad, hann) + log(clamp 1e-5)."""

    def __init__(self):
        super().__init__()
        import torchaudio

        win = torch.hann_window(N_FFT, dtype=torch.float64)
        cos, sin = dft_bases(N_FFT)
        self.register_buffer("re", (cos * win).float()[:, None, :])
        self.register_buffer("im", (-sin * win).float()[:, None, :])
        fb = torchaudio.functional.melscale_fbanks(
            N_FFT // 2 + 1, 0.0, SR / 2, N_MELS, SR, norm=None, mel_scale="htk"
        )
        self.register_buffer("fb", fb.float())  # [K, M]

    def forward(self, wave):  # [1, S]
        x = F.pad(wave[:, None, :], (N_FFT // 2, N_FFT // 2), mode="reflect")
        re = F.conv1d(x, self.re, stride=HOP)
        im = F.conv1d(x, self.im, stride=HOP)
        mag = torch.sqrt(re * re + im * im)  # [1, K, N]
        mel = torch.matmul(mag.transpose(1, 2), self.fb)  # [1, N, M]
        return torch.log(torch.clamp(mel, min=1e-5))


class Prep(nn.Module):
    """Text embedding (cond and dropped-text uncond) folded with the audio prompt
    through the cond/text columns of input_embed.proj, so a step only adds x."""

    def __init__(self, dit):
        super().__init__()
        self.te = dit.text_embed
        w = dit.input_embed.proj.weight
        self.register_buffer("wc", w[:, N_MELS : 2 * N_MELS].detach().clone())
        self.register_buffer("wt", w[:, 2 * N_MELS :].detach().clone())
        self.register_buffer("b", dit.input_embed.proj.bias.detach().clone())

    def embed(self, ids, mask):
        te = self.te
        x = te.text_embed(ids)
        n = ids.shape[1]
        x = x + te.freqs_cis[:n, :].unsqueeze(0)
        keep = (~mask).unsqueeze(-1).to(x.dtype)
        x = x * keep
        for block in te.text_blocks:
            x = block(x) * keep
        return x

    def forward(self, text, cond):  # text: [1, N] vocab ids, -1 = padding
        ids = text + 1
        mask = ids == 0
        t_cond = self.embed(ids, mask)
        t_uncond = self.embed(torch.zeros_like(ids), mask)
        a = F.linear(cond, self.wc) + F.linear(t_cond, self.wt) + self.b
        u = F.linear(t_uncond, self.wt) + self.b  # dropped audio prompt
        return torch.cat((a, u), dim=0)


class Step(nn.Module):
    def __init__(self, dit):
        super().__init__()
        self.dit = dit
        self.register_buffer("wx", dit.input_embed.proj.weight[:, :N_MELS].detach().clone())

    def forward(self, x, ctx, t, cfg):
        dit = self.dit
        h = F.linear(x, self.wx) + ctx  # [2, N, D]
        h = dit.input_embed.conv_pos_embed(h) + h
        temb = dit.time_embed(t)
        temb = torch.cat((temb, temb), dim=0)
        n = x.shape[1]
        rope = dit.rotary_embed(torch.arange(n, device=x.device))
        for block in dit.transformer_blocks:
            h = block(h, temb, mask=None, rope=rope)
        h = dit.norm_out(h, temb)
        out = dit.proj_out(h)
        pred, null = out[0:1], out[1:2]
        return pred + (pred - null) * cfg


class Vocoder(nn.Module):
    """Vocos backbone + ISTFT head ("same" padding) with irfft as a matmul and
    overlap-add as a transposed convolution."""

    def __init__(self, vocos):
        super().__init__()
        self.backbone = vocos.backbone
        self.out = vocos.head.out
        win = vocos.head.istft.window.double()
        cos, sin = dft_bases(N_FFT)
        scale = torch.full((N_FFT // 2 + 1, 1), 2.0, dtype=torch.float64)
        scale[0] = scale[-1] = 1.0
        # irfft: frame[n] = 1/N sum_k c_k (Re X_k cos - Im X_k sin); imag of DC/Nyquist ignored.
        bre = scale * cos / N_FFT
        bim = -scale * sin / N_FFT
        bim[0] = bim[-1] = 0
        self.register_buffer("bre", (bre * win).float())  # [K, n_fft], window applied
        self.register_buffer("bim", (bim * win).float())
        self.register_buffer("eye", torch.eye(N_FFT)[:, None, :])  # overlap-add kernel
        self.register_buffer("win_sq", (win * win).float()[None, :, None])

    def forward(self, mel):  # [1, N, 100]
        h = self.backbone(mel.transpose(1, 2))
        h = self.out(h).transpose(1, 2)  # [1, n_fft+2, T]
        k = N_FFT // 2 + 1
        mag = torch.clamp(torch.exp(h[:, :k]), max=1e2)
        p = h[:, k:]
        re, im = mag * torch.cos(p), mag * torch.sin(p)
        frames = torch.matmul(re.transpose(1, 2), self.bre) + torch.matmul(im.transpose(1, 2), self.bim)
        y = F.conv_transpose1d(frames.transpose(1, 2), self.eye, stride=HOP)  # [1, 1, L]
        env = F.conv_transpose1d(self.win_sq.expand(1, N_FFT, frames.shape[1]), self.eye, stride=HOP)
        pad = (N_FFT - HOP) // 2
        y = y[:, 0, pad:-pad] / env[:, 0, pad:-pad]
        return y


def export(module, args, path, names, outputs, axes):
    torch.onnx.export(
        module, args, str(path), input_names=names, output_names=outputs,
        dynamic_axes=axes, opset_version=OPSET, dynamo=False, do_constant_folding=True,
    )
    print("wrote", path, path.stat().st_size // 1_000_000, "MB")


def main():
    out = Path(sys.argv[1] if len(sys.argv) > 1 else "f5-myanmar-onnx")
    out.mkdir(parents=True, exist_ok=True)
    from huggingface_hub import hf_hub_download
    from f5_tts.infer.utils_infer import load_model
    from f5_tts.model import DiT
    from vocos import Vocos

    get = lambda f: hf_hub_download(REPO, f, revision=REVISION)
    cfg = dict(dim=1024, depth=22, heads=16, ff_mult=2, text_dim=512, conv_layers=4)
    cfm = load_model(DiT, cfg, get("model.safetensors"), mel_spec_type="vocos", vocab_file=get("vocab.txt"), device="cpu")
    cfm = cfm.float().eval()
    dit = cfm.transformer
    vocos = Vocos.from_pretrained(VOCOS).eval()

    n = 400
    with torch.inference_mode(False), torch.no_grad():
        wave = torch.randn(1, (n - 1) * HOP) * 0.1
        export(Mel(), (wave,), out / "mel.onnx", ["wave"], ["mel"], {"wave": {1: "s"}, "mel": {1: "n"}})
        text = torch.full((1, n), -1, dtype=torch.long)
        text[0, :120] = torch.randint(0, 2626, (120,))
        cond = torch.randn(1, n, N_MELS)
        export(Prep(dit), (text, cond), out / "prep.onnx", ["text", "cond"], ["ctx"],
               {"text": {1: "n"}, "cond": {1: "n"}, "ctx": {1: "n"}})
        ctx = Prep(dit)(text, cond)
        x = torch.randn(1, n, N_MELS)
        t = torch.tensor([0.3])
        c = torch.tensor([2.0])
        export(Step(dit), (x, ctx, t, c), out / "step.onnx", ["x", "ctx", "t", "cfg"], ["flow"],
               {"x": {1: "n"}, "ctx": {1: "n"}, "flow": {1: "n"}})
        export(Vocoder(vocos), (cond,), out / "vocos.onnx", ["mel"], ["wave"], {"mel": {1: "n"}, "wave": {1: "s"}})

    shutil.copy(get("vocab.txt"), out / "vocab.txt")
    shutil.copy(get("ref_sample.wav"), out / "ref_sample.wav")
    (out / "ref_sample.txt").write_text(REF_TEXT + "\n", encoding="utf-8")
    (out / "config.json").write_text(json.dumps({
        "source": f"https://huggingface.co/{REPO}", "revision": REVISION, "vocoder": VOCOS,
        "sample_rate": SR, "hop_length": HOP, "n_mels": N_MELS, "steps": 32, "cfg_strength": 2.0,
        "sway_sampling_coef": -1.0, "sec_per_syllable": 0.28, "tail_buffer": 0.45,
    }, indent=2) + "\n", encoding="utf-8")
    print("done:", out)


if __name__ == "__main__":
    main()
