# Sarphat (Python) → Sarphat (Rust) rewrite plan

Goal: replace the Python 3.12 + PySide6/QML app with one Rust codebase. It must do
everything 0.2.0 does on macOS (arm64), Windows (x64, arm64) and Linux (x64, arm64):
EPUB read-along with highlighting, Nara Mini v1 and Howard 0.6B, MP3 export with
chapters, library, bookmarks, Burmese UI and media keys. It must also keep every
existing user's library, settings, models and voices working with no migration step.

Why: a smaller, faster-starting app with no Python runtime or PyInstaller bundle,
no Qt/WebEngine shipped (about 200 MB today), a native GPU-rendered UI (GPUI), real threads with no GIL in the
audio path, one static binary for the CLI, and type-checked code in the parts
that are hard to change safely today (reader state machine, worker, exporter).

Non-goals for 1.0: new features, new models, and changes to the UI design. The
rewrite reaches parity first. Visual changes come after.

## 0. Phase 0 results (2026-12-08, Apple M1 Pro)

Spike code is in `rust/spikes/` (throwaway). CI for the other targets is in `.github/workflows/rust-spikes.yml`.

| Spike | Result | Decision |
|---|---|---|
| **A. Howard MLX vs GGUF (Metal)**: `bench_howard.py`, 20 Burmese segments, same voice and seed | MLX: RTF **0.495** total (median 0.49, p90 0.55), load 5.9 s. GGUF Q4_K_M resident server: RTF **0.398** (median 0.41, p90 0.45), load 2.0 s. Q8_0 was not installed, so it was not measured | GGUF passes the speed gate: it is **20 % faster** and loads 3× faster. **Drop MLX** unless the listening check (below) finds a quality gap. A/B files: `rust/spikes/out/howard/AB-mlx-then-gguf.wav` (not committed) |
| **B. GPUI reader**: `gpui-reader`, the native book page | Burmese shapes correctly with Noto Sans Myanmar and Padauk (CoreText). The segment highlight works, including a segment that wraps across lines. A 720-paragraph chapter loads in 0.16 s and scrolls with the highlight. Release binary is **4.7 MB**. Two GPUI gaps were found and worked around (next rows) | GPUI is viable for the reader. Click-to-segment is wired up but **not yet tested by hand** |
| B1. GPUI line wrapping | `LineWrapper` measures text one character at a time and treats every non-Latin/Cyrillic character as a break point (the CJK rule). Burmese lines then break **inside syllable clusters**, for example ကြောင့် splitting between ေ and က, leaving broken glyphs | The reader does its own line breaking: ICU4X `LineSegmenter` (Burmese dictionary/LSTM) finds the break points, GPUI's `shape_line` measures real shaped widths, and each line renders as unwrapped text. Verified: breaks land on word boundaries |
| B2. GPUI `list` scrolling | `scroll_to_reveal_item` counts unmeasured items as zero height, so a jump far ahead lands short (aimed at paragraph 323, showed about 10–28). List items are also cached, so a changed highlight needs `splice` | Use `ListState::scroll_to(ListOffset { item_ix, .. })`, which is item-based, for far jumps, and `scroll_to_reveal_item` for near ones. `splice` the old and new paragraph when the highlight moves. Verified at segment 705 of 1560 |
| **C. `ort` + `cpal`**: `audio-onnx` | macOS: ONNX Runtime (rc.15, prebuilt, linked statically) runs a test model and loads the real Nara `shoon` encoder (1.3 s) and decoder (2.7 s). cpal plays through CoreAudio. The device has no 24 kHz F32 mode, so the stream opens at 48 kHz and needs resampling. Release binary 18.7 MB. **Thin LTO breaks the link** (`___isPlatformVersionAtLeast` undefined, from the static ORT) | Confirms `rubato` is needed in the player. LTO stays off until it is fixed by linking `clang_rt` or using ORT `load-dynamic`. **Windows x64/arm64 and Linux x64/arm64 are still unverified**: they run when the spike workflow runs |

**CI on the other targets** (spike workflow, first run): Windows x64 and **Windows arm64 pass every step**. That covers ORT's prebuilt binaries running a model, cpal (WASAPI), and the GPUI and ICU4X build. On Linux x64 and arm64, ORT runs, but the audio step failed: the runners list ALSA's `default` device with no sound card behind it, so the stream cannot open. The spike now treats that as "no device", and the Linux GPUI build result comes with the next run. macOS was still queued.

Still open from Phase 0:
1. **Listen** to the A/B file and decide whether Q4_K_M sounds as good as MLX. Optionally download Q8_0 and run `uv run python rust/spikes/bench_howard.py --quants Q4_K_M,Q8_0`.
2. Linux GPUI build, and the macOS CI job, on the next spike run.
3. Click-to-segment, and the GPUI reader on Windows (DirectWrite) and Linux (cosmic-text), checked by hand.

## 0.1 Phase 1 status (core text and data)

Done in `rust/crates/sarphat-core` and `rust/crates/sarphat-cli`, checked by `cargo test` against fixtures generated from the Python code (`rust/tools/gen_parity_fixtures.py`):

| Module | Parity |
|---|---|
| `paths` | Same data and cache folders as platformdirs (test per OS), `SARPHAT_HOME`, atomic JSON writes |
| `settings` | Same keys, defaults and order. A file written by Python 0.2.0 round-trips **byte for byte**; unknown keys are kept |
| `library` | Import, duplicates, positions, exports, bookmarks, remove. Python's `library.json` round-trips **byte for byte** |
| `epub` | Identical extraction (metadata, chapter titles, files, text) for the test books **and two real library books** (local-only check, as the books can't be committed) |
| `text::splitter` | Identical spans and segments to Python in syllable mode (corpus × 3 limits, merge on and off). ICU mode matches the Swift golden file except line 7, which is also a reviewed difference in Python |
| `text::zawgyi` | myanmartools detector ported. Probabilities match to 1e-12 |
| CLI | `sarphat split` (output identical to Python with `SARPHAT_NO_ICU=1`) and `sarphat epub` (info or chapter text) |

Decisions made on the way:
- **Word breaks: ICU4X dictionary mode, filtered to syllable boundaries.** The LSTM model (`new_auto`) splits real words: မှာ|ကြား ("instruct") made the splitter break after မှာ as if it were a particle. Dictionary mode gets these words right but once broke inside a syllable (တစ်ကြော|င်း), hence the filter. The reader's line breaking (§5) should use the same setup.
- **Zawgyi → Unicode conversion is not ported yet**, only detection. That matches what 0.2.0 does in packaged builds, which ship without PyICU. A rule-based converter is still to do.

Not done: `paragraphs_from_html` returns plain paragraphs only. The block model for the reader (§5) comes with the reader work.

## 0.2 Phase 2 status (engines and download)

Done in `sarphat-core::models` (catalog, downloader) and the new `rust/crates/sarphat-tts` (engines, worker, audio helpers):

| Part | Parity |
|---|---|
| `models::catalog` | Same repos, revisions, files, sizes and SHA-256 sums as `catalog.py`. `segment_params` now reads it |
| `models::download` | Same files on disk (`<data>/models/<id>/<backend>/<repo path>`), `.part` resume with Range requests (416 = complete, 200 = restart), retries with backoff, SHA-256 check, free-space check (need + 50 MB), cancel, remove, disk usage. Checked with a live interrupted-and-resumed download (`examples/download_check.rs`). HTTP is `ureq` |
| Nara frontend | Full port of `g2p_my`, `char_map`, `my_numbers`, `nara_names` and Sarphat's `latin.py`. Tables are generated from the Python source (`rust/tools/gen_nara_tables.py`); TSVs are embedded unmodified. Output (verbalized text, Nara pieces, g2p phonemes and errors, `to_phonemes` in spell and skip mode) is **identical** for 114 fixture cases and **5,948 paragraphs of two local books** (`rust/tools/gen_nara_fixtures.py`) |
| Nara ONNX engine | `ort` on CPU. Audio is **bit-identical** to the Python app (same PCM hash, local test). Speed is the same: RTF 0.11 warm, sessions load in 0.7 s |
| Howard GGUF | Resident `sarphat-tts-server` driver (same protocol, cancel line + grace + kill, restart after a crash) and the per-call `qwen-tts` fallback. RTF 0.33 warm, as in Python. Cancel-then-recover is tested through the worker |
| Worker | One thread owns the engine; priority queue (load < preview < reader < export, FIFO within a priority), cancel tokens, model switch unloads the old one, `call` for engine work, status callback |
| CLI | `sarphat models list|download|remove` (same output as Python) and `sarphat speak … -o out.wav`. MP3 output is `sarphat export` (Phase 3) |

Decisions and findings:
- **ort must be told to use the CPU.** ort rc.15's default device policy registers CoreML on macOS. With it, Nara loaded in 4.4 s, ran 2.5× slower and its audio differed from Python. `AutoDevicePolicy::PreferCPU` fixes all three.
- **MLX is an optional Howard backend on Apple silicon** (§3.3), served by `sarphat-mlx-server` (native/mlx/, Swift + mlx-audio-swift, built by `scripts/build_mlx_server.sh`) over the same line protocol as the GGUF server. GGUF stays the default; the model card offers GGUF / MLX when both can run.
- Tests that need installed models (`tests/engines.rs`) pass with a note when the model is missing, so CI stays green without downloads.

## 0.3 Phase 3 status (audio, reader, exporter)

Done in `sarphat-tts` (`audio::{mp3, npy, stretch, player}`, `exporter`, `reader`) and the CLI:

| Part | Parity |
|---|---|
| WSOLA | Literal port of audiotsm's `wsola` (its CBuffer and normalize buffers, float32 buffers with float64 frames). Output is **bit-identical** to the Python `time_stretch` at 0.5×, 0.75×, 1.25×, 1.5×, 2× and 3× (`tests/stretch.rs`) |
| Player | `SegmentPlayer`: same queue, rate re-timing of unstarted segments, `skip_seconds`, `position`, `queued_seconds`, volume, segment events on a notifier thread. Output is cpal on its own thread; when the device can't open 24 kHz it resamples linearly in the callback. `cpal` sits behind the default `device` feature. Checked on the Mac with `sarphat play` (2.52 s clip plays in 2.52 s; in 1.26 s at 2×) |
| Reader | `ReaderModel`: generate-ahead thread, buffering by measured RTF (3–45 s lead), follow, next/previous/paragraph, ±15 s skip, pause, voice and model change, `audio_for_export`, WAV export. `on_change` fires outside the reader lock. The Python reader tests are ported, plus one for buffering, seeking and pausing (`tests/reader.rs`) |
| MP3 and ID3 | LAME CBR mono, ID3v2.3 TIT2/TALB/TPE1/TRCK/TCON/COMM/APIC, CHAP/CTOC for the single file. mutagen reads every frame of a Rust-written file |
| Export cache | `.npy` files byte-identical to `np.save`, same paths, so Python's cache is reused and the other way round |
| Exporter | Queue, pause/resume, cancel (keeps the cache for resume), "while the reader plays" gate, per-chapter / single / both, estimates. Tests use `FakeEngine` (`tests/exporter.rs`) |
| CLI | `sarphat export book.epub --chapters 1-3 --out dir [--single-file|--both] --bitrate --model --voice --backend --english` and `sarphat play file.wav --speed --volume` |

| Voice clips | `audio::voice_clip`: decode with symphonia (WAV, MP3, FLAC, OGG, M4A/AAC), else afconvert/ffmpeg; Kaiser-windowed sinc resampling to 24 kHz instead of soxr; same silence trim, 15 s cap and 0.9 peak; same `voices/<model>/<slug>-<time>.{wav,name,txt}` files; cpal microphone `Recorder` with a live level. An MP3 gives a clip of the same length and alignment as Python's `load_file`. CLI: `sarphat voices list|add|record|remove` |
Differences from §4: the segment-changed event fires when the device callback pulls the segment's first block,
as in Python, not from markers in a ring; resampling is linear, not `rubato`.

## 0.4 Phase 4 status (app shell)

The GPUI app is `rust/crates/sarphat-app` (binary `Sarphat`). Assets (icons, fonts, samples, the Burmese `.ts` file) are copied into `assets/` and embedded with `rust-embed`, so the binary no longer needs the Python tree.

| Part | State |
|---|---|
| Library | Grid with covers (loaded on a thread), progress, search (IME-capable text input adapted from gpui's example), delete on hover, import by dialog or drag-and-drop, empty state, mini player and export pill |
| Reader page | Native page from §5: ICU4X line breaks + shaped widths, one `list` item per paragraph, the chapter title as a heading, highlight of the playing segment, bookmarked highlights, dim-the-rest, click a sentence to read from it, follow-along scrolling (item jump for far, reveal for near), opens at the last position |
| Player | Play/pause, ±15 s, previous/next chapter, speed −/+ and click-to-cycle, elapsed/remaining, status (loading, buffering, errors), sleep timer (15/30/60 min, end of chapter), follow toggle, voice button |
| Sheets | Contents (chapters + bookmarks), Voice (model switch mid-chapter, voices with preview, English words for Nara, add a Howard clip from a file or the microphone), Appearance (themes incl. auto, font, size, line height, paragraph spacing, margins, dim), Export (range, files, bitrate, folder, estimate, progress, pause/cancel), Voices & Models (download with progress/cancel/resume, delete, GGUF quality, disk usage), Settings (language, paragraph pause, export while listening, follow along), Shortcuts, Onboarding (sample, download, use) |
| Behaviour | Ported from `AppController`: chapter auto-advance and "finished", position saving, RTF recording, preview cache, reader audio reused by export, autoplay once a model finishes loading |
| i18n | English source strings; Burmese read from the Python app's `sarphat_my.ts` at startup (270 strings). Language follows the OS or the setting |
| Media keys | souvlaki: Now Playing (macOS) and MPRIS (Linux) with play/pause/next/previous. Windows SMTC needs the window handle and is not wired yet |
| Shortcuts | Space, ←/→, ⇧←/→, ⌘←/→, J/L, [ ], ⌘B, ⌘T, ⌘O, ⌘,, ?, Esc. Bare keys are bound to `Sarphat && !TextInput`, so typing in a field is not taken |
| Check | `SARPHAT_SMOKE=1 Sarphat` opens the first book, reads it silently, logs segment changes and quits: model load → synthesis → playback → highlight works end to end in the GUI process |

Not done yet (Phase 4 follow-ups): paged layout (`one`/`two`), images in the page, text selection and the right-click menu, in-book search, Windows media keys. The §10 checklist still needs a **pass by hand** on all three OSes; the window has not been looked at by a person yet.

## 0.5 Phase 5 status (packaging and release)

| Part | State |
|---|---|
| Packages | `rust/packaging/package.sh <target>` builds release binaries and assembles: macOS `Sarphat.app` (Info.plist with the same bundle id, EPUB document type and microphone text; CLI and qwentts in `Contents/Resources/bin`), Windows zip (`Sarphat.exe` with the icon embedded, `bin/`), Linux tar.gz (`Sarphat`, `bin/`, `.desktop`, icon), plus a CLI-only archive per target. The GUI binary is `sarphat-app` in Cargo because `Sarphat` and `sarphat` collide on case-insensitive file systems. The macOS app is **53 MB** (Python build: ~250 MB) |
| Release workflow | `release.yml` on this branch: same `v*` tag trigger, matrix, secrets, signing (`scripts/macos_sign.sh`, new `rust/packaging/entitlements.plist` without JIT/dlopen), DMG and notarization. The tag must match `rust/Cargo.toml`. qwentts is still built by `scripts/build_qwentts.py` |
| Checked | The packaged app passes `SARPHAT_SMOKE=1` and the packaged CLI runs `models list` on macOS. Windows and Linux packaging runs for the first time in CI |

Left for the user to decide or for later:
- **Removing the Python tree** waits until the Rust app has had its by-hand test (§10); `master` keeps shipping Python until this branch is merged.
- Howard in-process FFI (qwentts as a static library) is not done; the resident-server subprocess works and is what ships.
- cargo-packager installers (NSIS, AppImage, .deb) instead of zip/tar.gz; Windows media keys; LTO with static ORT.
- `scripts/release.sh` still bumps the Python version; bump `rust/Cargo.toml` by hand for a Rust release.

## 1. What exists today (scope to port)

| Python module | Lines | Responsibility | Rust replacement |
|---|---|---|---|
| `epub/zip_book.py` | 357 | EPUB 2/3: container → OPF → spine → nav/NCX, spine files merged into TOC chapters, HTML → paragraphs | `sarphat-core::epub`: `zip` + `quick-xml` (OPF/NCX/nav) + `html5ever`/`scraper` (XHTML bodies). **Port our own rules** so chapter merging and paragraph text stay identical. Also extract a **block model** for the native reader (§5): headings, paragraphs with bold/italic runs, images, rules |
| `text/normalize.py` | 66 | NFC, Zawgyi detect (`myanmartools`) + convert (PyICU) | `unicode-normalization`; port the myanmartools Markov detector (Apache-2.0, small model file); Zawgyi→Unicode with a ported rule-based converter (Rabbit, MIT). Removes the optional PyICU dependency |
| `text/burmese_words.py` | 84 | Word breaks: ICU, or a syllable regex fallback | `icu_segmenter` (ICU4X, pure Rust, includes Burmese dictionary/LSTM data). It is always available, so the fallback path goes away. The reader's line breaking uses it too (§0, B1) |
| `text/splitter.py` | 291 | Passage splitter, per-model limits | Straight port with `regex`. Must pass `tests/fixtures/splitter_golden_swift.json` |
| `tts/catalog.py`, `download.py` | 480 | Model catalog, resumable SHA-verified HF downloads | `sarphat-core::models`: static catalog, `reqwest` (rustls) with `Range` resume, `sha2`, progress over a channel. Same on-disk layout |
| `tts/base.py`, `worker.py` | 276 | `TTSEngine` protocol, single priority worker | `trait TtsEngine`; one dedicated thread owns the engine, jobs come from a `BinaryHeap` priority queue, each job has a cancel token, results return on a `oneshot` |
| `tts/nara_onnx.py` + `nara_frontend/` | 156 + ~600 + TSVs | Nara Mini: Burmese G2P, numbers, names, Latin; encoder → length regulation → INT8 decoder | `ort` 2.x (ONNX Runtime, CPU EP; CoreML/DirectML later). Port the frontend to Rust and embed the TSVs with `include_str!`. Golden-test the phoneme IDs against Python |
| `tts/howard_gguf.py` + `native/qwentts/` | 369 + 280 | Resident `sarphat-tts-server` subprocess, CLI fallback | **Phase 1:** keep the subprocess protocol and port the driver. **Phase 2:** build qwentts.cpp as a static lib (`cmake` crate + `bindgen`/`cxx`) and call it in-process. Then the server binary and the CLI fallback go away |
| `tts/howard_mlx.py` | 103 | Howard on MLX via `mlx-audio` | **Decision gate (§3.3).** Rust has no maintained Qwen3-TTS on MLX. Default plan: drop MLX and use GGUF on Metal on Apple silicon |
| `audio/player.py` | 236 | Gapless segment queue, WSOLA speed, segment-change callback | `cpal` output stream fed by a lock-free ring (`rtrb`). Port WSOLA from `audiotsm` (about 200 lines) so speed changes sound the same |
| `audio/export.py` | 155 | WAV/MP3, ID3 with CHAP/CTOC, cover art | `mp3lame-encoder` (static LAME), `id3` crate (supports CHAP/CTOC/APIC), `hound` for WAV |
| `audio/voice_clip.py` | 226 | Decode/trim/resample user voice clips | `symphonia` (decode WAV/MP3/M4A/FLAC) + `rubato` (resample to 24 kHz) |
| `reader.py`, `exporter.py` | 731 | Read-ahead by measured RTF, follow/skip; background export with segment cache | `sarphat-core::reader` / `::exporter`: the same state machines as explicit enums, driven by events on a channel. Unit-tested with a fake engine, as `tests/fakes.py` does today |
| `library.py`, `settings.py`, `paths.py` | 359 | `library.json`, `settings.json`, atomic writes, `SARPHAT_HOME` | `serde` + `serde_json`, `directories`, `tempfile::NamedTempFile::persist`. **Same file names, same JSON schema, same folders** |
| `__main__.py` | 230 | CLI: `models`, `speak`, `export`, `split` | `clap` subcommands with the same names and flags |
| `ui/controllers.py` | 1878 | AppController / ReaderBridge: properties, slots, list models | GPUI entities: `AppState` (model) plus one view per screen; core events arrive over a channel and update entities on the foreground executor (§2). The Qt property and signal glue goes away |
| `ui/qml/*.qml` | ~3,500 | 25 QML components | GPUI views, one per QML file, built on `gpui-component` widgets where they fit (buttons, popovers, sliders, toggles, select, sheet) (§2) |
| `ui/epub_scheme.py`, `ui/web/reader.{js,css}` | 156 + 224 | `epub://` scheme, composed chapter pages, highlight script | **Removed.** The book page becomes a native GPUI view over the extracted block model (§5). There is no web view, no `epub://`, and no DOM alignment, because highlight ranges come from the same extraction as the spoken text |
| `ui/os_media.py` | 142 | Now Playing / SMTC / MPRIS | `souvlaki` (one crate for all three OSes) |
| `i18n/sarphat_my.ts` | 270 strings | Qt Linguist translations | Convert once to Fluent (`locales/my.ftl`, `en.ftl`) with a script; look strings up with a `t!()` helper. The Burmese translations carry over |

## 2. Tech choices

- **Workspace layout**
  ```
  crates/
    sarphat-core/    # epub, text, models, tts, audio, reader, exporter, library, settings (no UI)
    sarphat-nara/    # Nara frontend (G2P) + ONNX engine
    sarphat-howard/  # qwentts.cpp build + FFI + engine
    sarphat-cli/     # `sarphat` CLI binary (clap)
    sarphat-app/     # GPUI app: views, reader page, theme, i18n, media keys
  ```
  The core has no UI dependency, so the CLI, the tests and the app all use the same code.

- **UI: GPUI** (`gpui` 0.2 from crates.io, Zed's GPU-rendered framework), plus
  **`gpui-component`** for standard widgets. GPUI shapes text with the platform engine
  (CoreText, DirectWrite, cosmic-text on Linux), so Burmese renders correctly with the
  bundled Noto Sans Myanmar and Padauk, loaded with `text_system().add_fonts`.
  The QML screens (Library, Reader, MiniPlayer, Settings, Voice/Appearance popovers,
  Onboarding, Export sheet, ContentsDrawer, Shortcuts, Toast) become GPUI views with the
  same layout and the same Lucide SVG icons (`svg()` element).
  - Chosen by the project owner over Tauri and egui. egui's text renderer does not do complex-script
    shaping. A web-view shell would keep `reader.js` but ships a second UI stack.
  - Cost: the book page is no longer HTML, so the reader needs its own block layout (§5). EPUB CSS is not
    applied: the app theme decides the look, as the reader CSS mostly did already.
  - Pin `gpui` and `gpui-component` to exact versions. GPUI's API changes between releases.
- **Concurrency:** `std::thread` for the TTS worker and the audio callback.
  `tokio` only where I/O is async (downloads). `crossbeam-channel` from the core to the
  app, drained by a task on GPUI's foreground executor that updates entities. No `async` in the audio or inference path.
- **Errors/logging:** `thiserror` in the library crates, `anyhow` in the binaries, `tracing` +
  `tracing-appender` (rolling log in the data dir).
- **Toolchain:** stable Rust, pinned in `rust-toolchain.toml`. MSRV is whatever `gpui` and `ort` need (ort rc.15 needs 1.92).

## 3. TTS engines

```rust
pub trait TtsEngine: Send {
    fn spec(&self) -> &ModelSpec;
    fn sample_rate(&self) -> u32;               // 24_000 for both models
    fn load(&mut self, progress: &dyn Fn(&str)) -> Result<()>;
    fn voices(&self) -> Vec<Voice>;
    fn synthesize(&mut self, text: &str, voice: &Voice, cancel: &CancelToken) -> Result<Vec<f32>>;
}
```

The rules from today stay: one generation at a time, priority order preview > reader > export,
only one model loaded, cancel checked between pieces/frames, and speaker refs cached per voice.

### 3.1 Nara Mini v1 (ONNX): low risk

- `ort` with `load-dynamic` off. ONNX Runtime is linked or downloaded at build time for each target, including windows-arm64 and linux-arm64 (check that `ort` has prebuilt binaries for both; if not, build ORT in CI and cache it).
- Port `nara_frontend` file by file: `char_map`, `g2p_my`, `my_numbers`, `nara_names`, `latin`, `nara_frontend`. Keep the Apache-2.0 `LICENSE`/`NOTICE` and mark modified files.
- **Golden test:** run the Python frontend over the splitter corpus and a number/name corpus once, save `{text → token ids}` to JSON, and require the Rust port to match exactly. Then compare audio: same IDs and the same ONNX model give bit-identical output on CPU.

### 3.2 Howard 0.6B GGUF (qwentts.cpp): medium risk

- `build.rs` in `sarphat-howard` uses the `cmake` crate to build qwentts.cpp at the pinned commit (`2edb35f8`), with features `metal` / `cuda` / `vulkan` / `cpu`, mirroring `scripts/build_qwentts.py`.
- Phase 1: port the `howard_gguf.py` subprocess driver (resident server, line protocol, cancel line, kill on timeout, CLI fallback). Behaviour matches today, which gives parity quickly.
- Phase 2: turn `sarphat-tts-server.cpp` into a small C API (`qt_load`, `qt_speaker_embed`, `qt_generate(cb, cancel_flag)`, `qt_free`) and bind it with `bindgen`. Generation runs in-process on the worker thread, and cancellation becomes an `AtomicBool` checked once per frame. This removes the subprocess, the temp WAVs and the stdin protocol.
- Keep `SARPHAT_QWENTTS*` env overrides only while Phase 1 is in use.

### 3.3 Howard on Apple silicon: decision gate

MLX through `mlx-audio` has no Rust equivalent. `mlx-rs` exists, but porting the Qwen3-TTS talker,
the code predictor, the speaker encoder and the 12 Hz codec onto it is a model port of its own, not a rewrite task.

**Gate (Phase 0):** on an M-series Mac, measure RTF and listen to the same 20 sentences
with (a) today's MLX engine and (b) qwentts.cpp Metal, using the resident server, Q8_0 and Q4_K_M.
- If GGUF Metal is within about 1.3× of MLX RTF and sounds the same: **drop MLX.** There is one Howard
  backend on every OS, and `SARPHAT_BACKEND=mlx` falls back to `gguf` with a log line.
  Users who downloaded the MLX weights are told once that Howard needs the GGUF files, and are offered the download and removal of the old MLX folder.
- If MLX is clearly better: ship 1.0 with GGUF only and track an `mlx-rs` port separately.
  Do **not** embed Python for this.

**Result (§0, A):** GGUF Q4_K_M on Metal has RTF 0.40 vs 0.50 for MLX and loads in 2.0 s vs 5.9 s.
Speed passes. MLX is dropped unless the listening check finds a quality gap.

## 4. Audio

- **Playback:** a `cpal` stream at 24 kHz mono (resampled with `rubato` if the device cannot open 24 kHz).
  The player thread time-stretches each segment with WSOLA *before* it enqueues the segment, as today. Segment boundaries
  travel in the ring as markers, so the "segment changed" event fires when that sample is played, not when it is queued.
  Pause, resume, flush on seek, and a speed change that re-stretches only the queued segments that have not started.
- **WSOLA:** port audiotsm's WSOLA (frame 1024, synthesis hop 512, tolerance 512) and test it against
  output generated by the Python version for 0.75×, 1.25× and 1.5×.
- **Export:** silence 1/6 s between sentences and 1/2 s between paragraphs, LAME CBR (bitrate setting),
  per-chapter files or one file with CHAP/CTOC frames, TIT2/TPE1/TALB/TRCK/TCON/COMM/APIC. The segment cache
  in the cache dir keeps its current key scheme, so a cache from the Python build is reused.
- **Media keys:** `souvlaki` for play, pause, next and previous, plus now-playing title, chapter and cover.

## 5. Reader page (native GPUI)

- **Model.** `epub` extracts each chapter as blocks: `Heading{level, runs}`, `Para{runs}`, `Image{path}`,
  `Rule`. `runs` are text with bold/italic flags. The paragraph *text* (runs concatenated) is
  exactly what the splitter and TTS see, so a segment's `(paragraph, char_start, char_end)` is a
  range in that text. No alignment step is needed.
- **Layout.** One GPUI `list` item per block (virtualized). For each paragraph:
  1. Find break opportunities with ICU4X `LineSegmenter`. They are cached per paragraph.
  2. Fill lines greedily with `window.text_system().shape_line` widths. They are cached per (paragraph, width, font, size).
  3. Render each line as unwrapped `StyledText` whose highlight ranges and bold/italic runs are cut to that line.

  Do not rely on GPUI's built-in wrapping (§0, B1).
- **Read-along.** `set_current(seg)` updates the highlight, `splice`s the old and new paragraphs,
  and scrolls with `scroll_to(ListOffset)` for far jumps or `scroll_to_reveal_item` for near ones (§0, B2).
  Smooth scrolling is done with an animation on the list offset.
- **Input.** `InteractiveText::on_click` on each line's segment ranges gives segment clicks.
  A right click opens the context menu for bookmark, highlight and copy. Text selection
  (copy) needs our own selection handling across lines; it is a Phase 4 item and was not in 0.2.0 by default.
- **Images.** Decode from the zip with `image`, then show them with `img()` at most the column width.
- **Paged mode** (`turnPage` today): split the laid-out lines into viewport-height pages. It uses the same line cache.
- **Themes and typography** (font, size, line height, paragraph spacing, margins, column width) are
  values in `AppState`. A change invalidates the line cache and resets the list.

## 6. Data compatibility (must not break existing users)

- Same data dir: `directories::ProjectDirs` gives a different path than `platformdirs`
  on some OSes, so **compute the exact platformdirs paths** (`~/Library/Application Support/Sarphat`,
  `%LOCALAPPDATA%\Sarphat`, `$XDG_DATA_HOME/Sarphat`) and test them per OS. `SARPHAT_HOME` is unchanged.
- `library.json`, `settings.json`, bookmarks and highlights: serde structs with `#[serde(default)]` on
  every field and `#[serde(flatten)] extra: Map` to keep unknown keys. A round-trip test runs on
  JSON files saved from 0.2.0.
- `models/<id>/<backend>/` and `voices/` stay as they are, so nothing is downloaded again.
- Same bundle ID `app.myanmars.sarphat`, so macOS keeps the same permissions and the upgrade stays in place.

## 7. Testing strategy

Port every test in `tests/` to `cargo test` (with `insta` for snapshots):

| Today | Rust |
|---|---|
| `test_splitter.py` + `splitter_golden_swift.json` | Same golden file and exact match |
| `test_epub.py` | Same fixture EPUBs; chapter titles, merges and text snapshots |
| `test_catalog.py`, `test_library.py` | Unit tests; plus round-trip on 0.2.0 JSON |
| `test_worker_reader.py` (with `fakes.py`) | `FakeEngine` in `sarphat-core::testing`; tests for priority, cancel, read-ahead and skip |
| `test_export.py` | Parse the MP3 back with `id3` and check frames, chapter times and durations |
| `test_voice_clip.py`, `test_voice_fallback.py` | Same cases |
| `test_howard_gguf.py` | Protocol tests against a fake server binary (Phase 1); FFI smoke test behind a feature (Phase 2) |
| `test_dom_alignment.py` | Replaced by unit tests of the reader layout: every segment maps to line ranges whose concatenation is the segment text, no line breaks inside a grapheme cluster, and highlight and run cuts per line are correct |
| (new) | Nara frontend token-ID golden; WSOLA golden; data-dir path test per OS |

CI (`ci.yml`): `cargo fmt --check`, `clippy -D warnings`, and `cargo test` on all five
targets. The GGUF FFI is built with `cpu` on every target and with `metal` on macOS.

## 8. Packaging and release

- `cargo-packager` per target: macOS arm64 `.app`/`.dmg` (signed and notarized with the same secrets;
  `scripts/macos_sign.sh` keeps its `codesign` and `notarytool` steps), Windows x64/arm64 NSIS installer,
  and Linux x64/arm64 AppImage + `.deb`.
- Release builds keep LTO off until the static ONNX Runtime link issue is fixed (§0, C).
- The CLI ships as its own small archive per target, and is also placed in the app bundle.
- Icons: keep `AppIcon.icon`, `icon.icns` and `icon.ico`.
- Expected size: the GPUI reader spike is 4.7 MB and the ORT spike is 18.7 MB, so the app should be about
  30–40 MB with ggml and fonts, compared with about 250 MB+ today.
- `release.yml` keeps the same tag trigger, matrix and secrets. Only the build steps change.
  Windows-arm64 keeps `qwentts_optional`.

## 9. Phases and milestones

Each phase ends with something that runs. The Python app stays on `master` and keeps shipping until Phase 5.
The Rust work lives in `rust/` on a `rust-rewrite` branch and is merged at Phase 5.

| Phase | Work | Done when |
|---|---|---|
| **0. Spikes** (≈1 wk) | (a) MLX vs GGUF-Metal benchmark (§3.3). (b) GPUI reader: Burmese shaping, highlight, scrolling, click. (c) `ort` + `cpal` on all 5 targets | Results in §0. Open items listed there |
| **1. Core text and data** ✅ | `paths`, `settings`, `library`, `epub`, `normalize`, `burmese_words`, `splitter`; `sarphat split` CLI | Splitter golden + EPUB snapshots + 0.2.0 JSON round-trip pass. Done; see §0.1 (Zawgyi conversion still open) |
| **2. Engines and download** ✅ | catalog, downloader, worker, Nara (frontend + ONNX), Howard GGUF Phase 1 (subprocess); `sarphat models …` and `sarphat speak` | `speak` produces matching Nara audio; Howard GGUF works through the server. Done; see §0.2 |
| **3. Audio, reader, exporter** ✅ | cpal player + WSOLA, reader state machine, exporter, MP3/ID3, voice clips; `sarphat export` | `export book.epub --single-file` gives chapters and tags that match the Python build; reader tests pass with `FakeEngine`. Done; see §0.3 |
| **4. App shell** ✅ (by-hand pass pending) | GPUI app state and views, native reader page (§5), all screens, i18n (en/my), media keys, shortcuts, onboarding, model screen | Feature-parity checklist (§10) passes by hand on all 3 OSes. Built; see §0.4 |
| **5. Ship** ✅ (packaging; Python removal pending) | Packaging, signing, release workflow, Howard FFI (Phase 2), remove Python tree, update README | `v1.0.0` tag builds all 5 artifacts; upgrading from 0.2.0 keeps library and models |

Order inside phases is flexible, but Phase 1 → 2 → 3 is a strict dependency chain.
The reader page (§5) can start right after Phase 1, because it only needs the block model and segments. The rest of
Phase 4 can run in parallel with Phase 3 against `FakeEngine`.

## 10. Parity checklist (Phase 4 exit)

Import EPUB (2 and 3, Zawgyi book) · library grid/list, search, delete · open at the last position ·
TOC drawer · read-along highlight follows audio and scrolls · click a sentence to jump ·
pause, resume, skip ± · speed 0.5–2× without pitch change · sleep timer · bookmarks and highlights ·
themes and font size (Appearance popover) · voice popover with model/voice switch mid-chapter ·
add a custom Howard voice clip · model download, cancel, resume, delete, disk usage ·
export chapter, range or whole book, per-chapter files or a single file with chapters, cover art ·
mini player · media keys and Now Playing · keyboard shortcuts sheet · Burmese UI ·
onboarding on first run · CLI subcommands match `--help` from 0.2.0.

## 11. Risks

| Risk | Impact | Mitigation |
|---|---|---|
| GGUF Metal worse than MLX by ear | Howard is worse on Macs | Speed already passes (§0); listening check pending. Keep MLX as a separate `mlx-rs` track, never a 1.0 blocker |
| GPUI is young: API churn, thin docs, Windows/Linux less mature than macOS | Rework, platform bugs | Pin exact versions; keep GPUI code in `sarphat-app` only; run the reader spike on Windows and Linux early (§0 open items) |
| GPUI text gaps (wrapping, list scrolling; maybe selection or IME) | Broken Burmese layout | Our own line layout (§5) with unit tests; report or upstream fixes to Zed |
| Nara G2P port drifts from Python | Wrong pronunciation | Token-ID golden test over a large corpus before any audio work |
| `ort`/ggml prebuilt gaps on arm64 Windows/Linux | Missing engine on a target | Build from source in CI with caching; Howard stays optional on windows-arm64 as today |
| platformdirs path mismatch | Users "lose" their library | Hard-coded per-OS path test plus a startup probe of the old path |
| QML → GPUI UI rewrite is the largest single piece | Schedule | Keep the design and component boundaries 1:1 with the QML files; use `gpui-component` widgets; `FakeEngine` lets this start early |
| Static ONNX Runtime breaks with LTO on macOS | Bigger or slower binary | LTO off for now; fix by linking `clang_rt` or switching to `load-dynamic` |
