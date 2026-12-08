"""Phase 0 spike A: Howard 0.6B on MLX vs GGUF (qwentts.cpp, Metal, resident server).

Run from the repo root:  uv run python rust/spikes/bench_howard.py [--out DIR] [--n 20]

For each backend: load (timed), one warm-up segment, then N Burmese segments from
tests/fixtures/splitter_corpus.txt with the same voice and seed. Reports load time,
total RTF (generation seconds / audio seconds) and per-segment RTF, and writes WAVs
so the two backends can be compared by ear.
"""

from __future__ import annotations

import argparse
import json
import re
import statistics
import sys
import time
from pathlib import Path

import numpy as np
import soundfile as sf

from sarphat.text.splitter import split
from sarphat.tts.base import create_engine

ROOT = Path(__file__).resolve().parents[2]
BURMESE = re.compile(r"[က-႟]")


def segments(n: int) -> list[str]:
    out: list[str] = []
    for line in (ROOT / "tests/fixtures/splitter_corpus.txt").read_text(encoding="utf-8").splitlines():
        for seg in split(line, max_characters=140):
            if BURMESE.search(seg):
                out.append(seg)
    return out[:n]


def bench(backend: str, texts: list[str], out: Path, seed: int, **opts) -> dict:
    eng = create_engine("howard-0.6b", backend, seed=seed, **opts)
    t0 = time.perf_counter()
    eng.load()
    load_s = time.perf_counter() - t0
    voice = eng.voices()[0]
    eng.synthesize("မင်္ဂလာပါ။", voice)  # warm-up (kernel compile / server start)
    rows = []
    for i, text in enumerate(texts):
        t = time.perf_counter()
        audio = eng.synthesize(text, voice)
        gen = time.perf_counter() - t
        dur = len(audio) / eng.sample_rate
        sf.write(out / f"{backend}-{opts.get('quant', '')}-{i:02d}.wav", audio, eng.sample_rate)
        rows.append({"i": i, "chars": len(text), "gen_s": gen, "audio_s": dur, "rtf": gen / dur if dur else None})
        print(f"  [{backend}] {i:02d} chars={len(text):3d} gen={gen:5.2f}s audio={dur:5.2f}s rtf={gen / dur:.2f}", flush=True)
    eng.close()
    gen_total = sum(r["gen_s"] for r in rows)
    audio_total = sum(r["audio_s"] for r in rows)
    return {
        "backend": backend, **opts, "voice": voice.name, "load_s": round(load_s, 2),
        "rtf_total": round(gen_total / audio_total, 3),
        "rtf_median": round(statistics.median(r["rtf"] for r in rows), 3),
        "rtf_p90": round(sorted(r["rtf"] for r in rows)[int(len(rows) * 0.9) - 1], 3),
        "audio_s": round(audio_total, 1), "rows": rows,
    }


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--out", type=Path, default=ROOT / "rust/spikes/out/howard")
    ap.add_argument("--n", type=int, default=20)
    ap.add_argument("--seed", type=int, default=1234)
    ap.add_argument("--quants", default="Q4_K_M")
    args = ap.parse_args()
    args.out.mkdir(parents=True, exist_ok=True)
    texts = segments(args.n)
    print(f"{len(texts)} segments", flush=True)
    results = [bench("mlx", texts, args.out, args.seed)]
    for q in args.quants.split(","):
        results.append(bench("gguf", texts, args.out, args.seed, quant=q))
    (args.out / "results.json").write_text(json.dumps(results, ensure_ascii=False, indent=2))
    print("\nbackend  quant    load_s  rtf_total  rtf_median  rtf_p90")
    for r in results:
        print(f"{r['backend']:7}  {r.get('quant', '-'):7}  {r['load_s']:6}  {r['rtf_total']:9}  {r['rtf_median']:10}  {r['rtf_p90']:7}")


if __name__ == "__main__":
    sys.exit(main())
