# Phase 0 spikes

Throwaway code that tests the riskiest assumptions in `RUST_REWRITE_PLAN.md`
before the port starts. Results are in §0 of the plan. Not part of the app.

| Spike | What | Run (from the repo root unless noted) |
|---|---|---|
| B | GPUI reader: Burmese shaping, ICU4X line breaking, highlight, click, scrolling | in `spikes` (pass a chapter JSON with `paragraphs` and `segments`; the default is `out/book/0.json`): `cargo run --release -p gpui-reader -- [out/book/0.json] [--repeat 40] [--seg N] [--play] [--font Padauk]` |
| C | `ort` + `cpal` on every target | in `spikes`: `cargo run --release -p audio-onnx -- onnx audio-onnx/testdata/double.onnx`, then `... -- play audio-onnx/testdata/tone-24k.wav`. CI: `.github/workflows/rust-spikes.yml` |

`out/` and `target/` are git-ignored.
