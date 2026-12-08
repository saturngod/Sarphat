# Phase 0 spikes

Throwaway code that tests the riskiest assumptions in `RUST_REWRITE_PLAN.md`
before the port starts. Results are in §0 of the plan. Not part of the app.

| Spike | What | Run (from the repo root unless noted) |
|---|---|---|
| A | Howard MLX vs GGUF (Metal) speed, and WAVs to compare by ear | `uv run python rust/spikes/bench_howard.py [--quants Q4_K_M,Q8_0]` → `rust/spikes/out/howard/` |
| B | GPUI reader: Burmese shaping, ICU4X line breaking, highlight, click, scrolling | `uv run python rust/spikes/dump_chapters.py sample rust/spikes/out/book`, then in `rust/spikes`: `cargo run --release -p gpui-reader -- [out/book/0.json] [--repeat 40] [--seg N] [--play] [--font Padauk]` |
| C | `ort` + `cpal` on every target | in `rust/spikes`: `cargo run --release -p audio-onnx -- onnx audio-onnx/testdata/double.onnx`, then `... -- play audio-onnx/testdata/tone-24k.wav`. CI: `.github/workflows/rust-spikes.yml` |

`out/` and `target/` are git-ignored.
