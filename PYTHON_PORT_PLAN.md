# SagarGyi (Swift) → Sarphat (Python, cross-platform) port plan

Goal: replace the Swift/SwiftUI macOS app with one Python codebase that runs on
macOS, Windows and Linux, and turns EPUBs into Burmese speech with a **choice of two
TTS models** (Howard 0.6B and Nara Mini v1). The user picks a model, downloads it from inside the app, reads a
book while it is spoken segment by segment, and exports MP3 for the current
chapter or the whole book.

Every model sits behind one engine interface, so the reader, player and
exporter don't care which model or backend is in use.

## 1. What the Swift app does today (scope to port)

| Swift file | Responsibility | Python replacement |
|---|---|---|
| `ZipReader.swift`, `EPUBBook.swift` | Parse EPUB 2/3: container.xml → OPF → spine → nav.xhtml / toc.ncx; spine files merge into TOC chapters; HTML → plain text, one paragraph per line | `zipfile` (stdlib) + `lxml` (or `selectolax`) — **port our own logic**, not `ebooklib`, so the chapter-merging rules stay identical |
| `Library.swift` | Copy imported EPUBs into app data, `library.json` index, last-read chapter | `platformdirs` for the data folder, `json` + dataclasses; atomic write via temp file + `os.replace` |
| `ModelStore.swift` | Download Howard 0.6B weights + 2 reference voices with progress | **Model catalog + downloader** (§3.1): several models, per-model/per-backend file lists, `huggingface_hub` downloads with progress, resume, cancel, delete |
| `PassageSplitter.swift` | Sentence/clause/particle splitting for Burmese + English abbreviations; uses `NLTokenizer` for Burmese word boundaries | Straight port in pure Python (`regex` module for Unicode classes), with **per-model length limits** (§4). Word boundaries: **PyICU `BreakIterator`** with a Burmese **syllable-break regex** fallback when PyICU isn't installed (it's painful on Windows) |
| `SpeechEngine.swift` | Load model + voices, `synthesize(text, voice) -> float32[]`, one generation at a time, temp 0.65 / top-p 0.90 / rep 1.05 / max 340 tokens | `TTSEngine` protocol with one engine per model/backend (§3.2–3.4) |
| `SegmentPlayer.swift` | Gapless queue of per-segment buffers, pause/resume, speed without pitch change, segment-change callback | `sounddevice` output stream fed from a queue in its callback; speed via `audiotsm` (WSOLA, numpy-only) applied per segment before enqueue. Both models output 24 kHz mono, so one stream format |
| `ReaderModel.swift` | Generate ahead of playback, buffer by real-time factor, follow/skip, WAV export | Same state machine on a worker thread; UI observes via Qt signals |
| `ChapterExporter.swift` | Background queue: synthesize a chapter, join with pauses (1/6 s sentence, 1/2 s paragraph), LAME MP3, ID3 tags | Same, extended to **whole-book export** (§5): `lameenc` (prebuilt wheels, no ffmpeg) + `mutagen` for ID3 |
| `ContentView.swift` | Library sidebar, chapter list, reader with highlighted segment, controls, export UI | **PySide6 (Qt 6)**, plus a **Models** screen (§3.1) |

## 2. Tech choices

- **Python 3.12**, managed with **uv**; one `pyproject.toml` with optional extras, one per backend so users only install what their chosen model needs:
  - `sarphat[mlx]` → `mlx`, `mlx-audio` (environment marker `sys_platform == 'darwin' and platform_machine == 'arm64'`) — Howard on Apple silicon
  - `sarphat[gguf]` → binding to `qwentts.cpp` (GGML) — Howard everywhere
  - `sarphat[onnx]` → `onnxruntime` only — Nara Mini, **Burmese-only** (no `misaki` / `phonemizer-fork` / `espeakng-loader`, see §3.4)
  - `sarphat[icu]` → `PyICU`
  - Base install (no extra) = Nara Mini: smallest download, CPU-only, works on every OS. Packaged builds include `onnx` + `gguf` (+ `mlx` on the macOS arm64 build). No PyTorch in any shipped build.
- **UI: PySide6.** Native-looking on all three OSes, good text rendering for Myanmar script (bundle Noto Sans Myanmar / Padauk so Windows renders correctly), threads + signals fit the generate-ahead design.
- **Audio out:** `sounddevice` (PortAudio wheels on all OSes).
- **Resampling:** `soxr` (wheels everywhere) for user-supplied Howard reference clips (→ 24 kHz mono).
- **Packaging:** PyInstaller (or Briefcase) builds per OS: `.app` (macOS arm64), `.exe` installer (Windows), AppImage (Linux). Models are **never** bundled; the user downloads them from the Models screen.

## 3. TTS models

### 3.1 Model catalog, selection and download

Supported models — **two only** (both Apache-2.0, both 24 kHz mono). VoxCPM2 was considered and dropped: 2.3–4.6 GB download, slower than real time without a GPU, and not a Burmese fine-tune.

| Model | Type | Backends | Voices | Output | Download | Notes |
|---|---|---|---|---|---|---|
| [`aungzaythant/Howard-0.6B`](https://huggingface.co/aungzaythant/Howard-0.6B) | Qwen3-TTS 0.6B Burmese fine-tune (talker + code predictor + speaker encoder + 12 Hz codec) | **MLX** (`mlx/`), **GGUF** (`gguf/`) | Clone from a reference clip (x-vector); ship 2 presets from `assets/` | 24 kHz mono | MLX ≈ 1.3 GB; GGUF Q8_0 1.28 GB, Q4_K_M 0.92 GB | The current app's model. Best Burmese quality / code-switching |
| [`YeeNyunn/nara-mini-v1`](https://huggingface.co/YeeNyunn/nara-mini-v1) | Kokoro-based (StyleTTS2/iSTFTNet) | **ONNX Runtime** (CPU) | 4 presets: `shoon`, `thazin`, `ko-banyar`, `htet-myat` (one network per voice) | 24 kHz mono | Per voice: `onnx/<voice>/` (encoder, INT8 decoder, `voice.json`) — download only the voices the user picks | Small and fast, faster than real time on any CPU. Default model for low-end machines. No cloning. **Used Burmese-only** (no English G2P) |

Catalog in code (`sarphat/tts/catalog.py`) — static data, one entry per model × backend:

```python
@dataclass(frozen=True)
class ModelSpec:
    id: str                      # "howard-0.6b", "nara-mini-v1"
    display_name: str
    repo: str                    # upstream HF repo id (shown in UI, license source)
    backends: dict[str, BackendFiles]   # "mlx" | "gguf" | "onnx" → repo + revision + file globs + size
    sample_rate: int
    voice_kind: Literal["preset", "clone"]
    max_segment_chars: int       # splitter limit (§4)
    license: str
    attribution: str             # shown in About (Nara requires it)
```

**Models screen** (and a first-run wizard when nothing is installed):
- Lists each model with size, speed class ("fast on CPU" / "GPU recommended"), languages, license, and whether it runs on this machine (backend extra installed? GPU/Metal present?). Unavailable backends are shown disabled with the reason.
- **Download**: `huggingface_hub.snapshot_download(repo, revision=..., allow_patterns=...)` into `platformdirs.user_data_dir()/models/<id>/<backend>/` with a per-file progress bar (custom `tqdm_class` → Qt signal), cancel, and resume (HF resumes partial files). Verify against the repo's `SHA256SUMS` where published (Howard `gguf/`, Nara).
- For Howard GGUF the user chooses Q8_0 or Q4_K_M (codec is shared). For Nara the user ticks which of the 4 voices to fetch.
- **Delete** a model to free disk; show total disk use.
- **Select** the active model + voice; saved in `settings.json`. The reader and exporter use it; changing it mid-chapter regenerates from the current segment.
- Free disk space check before download; clear error on network failure, retry button.

### 3.2 Common interface

```python
@dataclass(frozen=True)
class Voice:
    id: str
    name: str
    kind: Literal["preset", "reference"]
    ref_audio: Path | None = None    # clone models
    ref_text: str | None = None      # optional transcript (Howard ICL cloning; not used in v1)

class TTSEngine(Protocol):
    spec: ModelSpec
    sample_rate: int
    def load(self, progress: Callable[[str], None]) -> None: ...
    def voices(self) -> list[Voice]: ...           # presets + user-added clips
    def synthesize(self, text: str, voice: Voice, cancel: threading.Event) -> np.ndarray: ...  # float32 mono
    def close(self) -> None: ...

def create_engine(model_id: str, backend: str | None = None) -> TTSEngine:
    # backend None → best available: mlx > gguf for Howard on Apple silicon;
    # gguf elsewhere; onnx for Nara.
    # SARPHAT_BACKEND overrides.
```

Rules carried over from Swift, for every engine:
- **One generation at a time** — a single worker owns the loaded model; requests go through a priority queue (`tts/worker.py`). Reader requests beat export requests. Only one model is loaded at once; switching unloads the old one.
- Cancellation checked between segments (and between decode steps where the backend allows).
- Free caches after each segment (`mx.metal.clear_cache()` on MLX).
- Clone voices: compute the speaker embedding / reference latent once per voice and cache it.
- User can add their own voice clip (WAV/MP3, trimmed to ~5–15 s, resampled to what the model wants) for Howard; stored in `voices/` in app data.

### 3.3 Howard 0.6B

**MLX (macOS Apple silicon)** — Python `mlx-audio` (same project as the `mlx-audio-swift` used today; supports Qwen3-TTS). Load the repo's `mlx/` folder. Call `model.generate(text=..., ref_audio=..., ref_text=None, lang_code="auto", temperature=0.65, top_p=0.90, repetition_penalty=1.05, max_tokens=340)` — check kwarg names against the pinned mlx-audio version. Milestone: output for a fixed seed/text sounds the same as the Swift app.

**GGUF (Windows / Linux / Intel Mac, and an option on Apple silicon)** — the repo **already publishes GGUF**: `gguf/Howard-0.6B-Q8_0.gguf` or `-Q4_K_M.gguf` (talker incl. tokenizer, code predictor, speaker encoder) + `gguf/Howard-12Hz-codec-Q8_0.gguf`, converted with [`qwentts.cpp`](https://github.com/ServeurpersoCom/qwentts.cpp) at commit `2edb35f8`. So no conversion work is needed — the runtime is decided:
1. Step one: build `qwentts.cpp` at that pinned commit (Metal / CUDA / Vulkan / CPU variants) and drive its `qwen-tts` CLI as a subprocess (`--model … --codec … --ref-wav … --lang auto --temp 0.65 --top-p 0.90 --sub-temp 0.15`, text on stdin, WAV out). Ship the binary inside the app bundle.
2. Step two: replace the subprocess with a `ctypes`/`pybind11` binding to keep the model resident between segments (the CLI reloads per call, which is too slow for reading).
- WAV-only (x-vector) cloning works on the stock build. Transcript-conditioned cloning needs the repo's `nonstreaming-icl.patch` + `QWENTTS_ICL_NONSTREAMING=1`; not needed for v1.
- Later option: upstream llama.cpp now supports Qwen3-TTS (`llama-tts` / `llama-server` `/tts`, prebuilt binaries for every OS). Howard's published GGUFs are `qwentts.cpp` format, so moving would need our own conversion of Howard's full-precision `model.safetensors` + `speech_tokenizer/` and a check that Burmese / `lang auto` works. Not v1.

### 3.4 Nara Mini v1

- ONNX Runtime, CPU (`CPUExecutionProvider`; try DirectML / CoreML providers later). One encoder/decoder session pair per voice; keep the active voice's sessions loaded.
- The repo ships a Python **text frontend** (`frontend/`: Burmese G2P, exceptions lexicon, number verbalization, English via Misaki/eSpeak). Vendor it into `sarphat/tts/nara_frontend/` at the pinned revision (Apache-2.0; keep `LICENSE`/`NOTICE`, mark modified files). Port `synthesize.py`'s per-piece loop into `NaraEngine.synthesize`.
- **Burmese-only — no English.** The Burmese path (`g2p_my.py`, `nara_frontend.py`, `char_map.py`, `nara_names.py`, `my_numbers.py`) is pure Python (stdlib only: `re`, `sys`, `pathlib`). eSpeak is imported only inside `english.py:to_tokens`, and only when the text contains Latin letters. So:
  - Don't vendor `english.py`; don't call `to_tokens`. Pipeline per piece: `verbalize` → `prepare_names` → **`strip_latin`** (ours) → `phonemize` → vocab ids.
  - `strip_latin` must run before `phonemize`, because `phonemize` passes Latin letters through as IPA symbols and they'd be mispronounced. Rules: romanized Burmese names (`Ko`, `Aung`, `Kyaw`…) are already turned into phonemes by `prepare_names`; short all-caps acronyms (≤ 5 letters, e.g. `BBC`, `NLD`) are spelled with Burmese letter names (`A`→`အေ`, `B`→`ဘီ`, …, a 26-entry table); any other Latin run is dropped (keep the segment's surrounding punctuation so pauses stay right).
  - The reader still shows the English word in the text; only the audio skips it. Add a per-book setting "English words: skip / spell letters". Users who need English read aloud should pick Howard.
  - Effect: no `misaki`, `phonemizer-fork`, `espeakng-loader` dependencies, no eSpeak data to package, and the GPL-3 eSpeak licensing question disappears.
- Limits: ≤ 508 phoneme tokens per piece → our splitter's `max_segment_chars` for Nara is ~200 chars, matching its own `split_speech`. Style vector chosen by token-count bin from `voice.json`.
- Attribution: show the required Nara Mini v1 notice in About and include `NOTICE` in the distribution.

### 3.5 Validation across models

Same 20 Burmese test sentences (plus mixed Burmese/English) through every model/backend: listen, ASR round-trip character error rate, and real-time factor per platform (M-series Mac, mid-range Windows laptop CPU, CUDA box). Publish the table in the Models screen as the "speed class".

## 4. Segmenting text for TTS

- `text/splitter.py` (port of `PassageSplitter`): paragraph → sentences on `။ ! ? …` and English sentence ends (with abbreviation list) → clauses on `၊` and particles → words (ICU / syllable regex) only when a piece is still too long.
- **Length limit per model** from `ModelSpec.max_segment_chars`: Howard ≈ the current Swift limit (340 tokens), Nara ≈ 200 chars (phoneme cap 508).
- Short pieces are merged up to the limit so the model gets natural prosody.
- Each `Segment` keeps `(chapter, paragraph, char_start, char_end, pause_after)` so the reader can highlight the exact span and export can insert 1/6 s (sentence) or 1/2 s (paragraph) silence.
- Text normalization before splitting: NFC, Zawgyi detection + conversion (`myanmartools`), Burmese numbers verbalized with Nara's `my_numbers.verbalize` for Nara; Howard reads digits itself (test, and use the same verbalizer if needed).

## 5. EPUB reader and MP3 export

**Reader** (full UI/UX design in §5a)
- Library, reader with read-along highlight, mini player, contents drawer — see §5a.
- Generate-ahead buffering by measured real-time factor (port `realTimeFactor` / `remainingAudioEstimate`); show "buffering" when synthesis falls behind (possible for Howard on slow CPUs).
- Remember last chapter + segment + scroll position per book.

**Export**
- **Current chapter → one MP3.**
- **Whole book →** a folder `<Book title>/NN - <Chapter title>.mp3` (one MP3 per chapter), with an option to also produce **one combined MP3** carrying ID3 `CHAP`/`CTOC` chapter frames (mutagen) so players show chapter marks. Optionally a range of chapters.
- ID3: title, album (book), artist (author), track n/N, cover art (from EPUB), comment with model + voice used.
- Encoder: `lameenc`, mono, 64–128 kbps (user setting), at the model's sample rate.
- Export runs as a background job queue with per-chapter progress, ETA from RTF, cancel, and **resume**: finished chapters are skipped; synthesized segments of the in-progress chapter are cached as raw float32 in `cache/<book>/<chapter>/` until the chapter's MP3 is written.
- Export shares the single TTS worker with the reader at lower priority; while the reader is playing, export pauses or slows (setting).
- The chapter list shows export status per chapter (none / queued / exporting % / done).

## 5a. UI/UX design — a professional EPUB reader with read-aloud

Design goal: it should feel like a calm, book-first reading app that also reads aloud — not a TTS tool with a text box. Reading comes first; audio controls stay small until they're needed. Clickable mockup (Reader, Library, Export sheet, Voices & Models): https://claude.ai/artifact/JWW3Tsbc64jdoTsb2w3UcM

### Principles
- **The book is the interface.** Chrome (toolbars, player) fades out while reading and comes back on mouse move / tap; full-screen focus mode with one key.
- **Listen and read are one mode.** Pressing play never leaves the page: the spoken sentence is highlighted where it is, and the page follows it.
- **Never lose your place.** If the user scrolls away while audio plays, follow-along pauses and a floating "Back to reading position" pill appears.
- **Honest about speed.** Show what's generated ahead (buffer bar) and the time left; never a silent hang.
- **Burmese-first typography.** Myanmar script needs taller line height and good fonts; defaults are tuned for it, not for Latin text.
- **Bilingual UI.** All strings in Burmese and English (Qt Linguist `.ts`), switchable in Settings; follows the OS language by default.

### Information architecture
```
Library ──open──► Reader ─┬─ Contents drawer (chapters, bookmarks, search results)
   │                      ├─ Appearance popover (font, size, spacing, theme, layout)
   │                      ├─ Voice popover (model, voice, speed, preview)
   │                      ├─ Export sheet (chapter / whole book)
   │                      └─ Mini player (bottom bar; expands to full player)
   └─ Settings: General · Voices & Models · Export · Shortcuts · About
First run: Welcome → choose a voice model (download + preview) → import a book
```

### Screens

**1. Library**
- "Continue" row on top: the last 1–3 books, large cover, chapter name, progress %, and a ▶ **Resume listening** button that opens the reader and starts audio at the saved sentence.
- Grid (covers) / list (table: title, author, progress, last opened, added) toggle; sort; search by title/author; filters: All · Reading · Finished · Exported.
- Each cover: progress ring, a small headphones badge if a chapter/book has been exported to MP3.
- Import: drag-and-drop EPUBs anywhere on the window, or **＋ Add books** (multi-select). Duplicate detection by OPF identifier.
- Context menu: Open, Export…, Show MP3 folder, Mark as finished, Remove from library.
- Empty state: illustration + "Drop an EPUB here" + **Add books** button.

**2. Reader**
- Top bar (auto-hides): ← Library · book title / chapter title · Contents · Search · Aa (Appearance) · Voice · Export · Bookmark.
- Page: centred text column (default ~ 70 characters wide for Latin, ~ 34–38 Myanmar syllables), generous margins. Layout choice: **scroll** (default, best for follow-along) or **paginated** (one or two pages, CSS columns) with arrow keys / click edges / swipe to turn.
- **Read-along highlight:** the current segment gets a soft tinted background with rounded corners; the previous segment fades out over ~200 ms. Optional "dim the rest" mode lowers contrast of other paragraphs. Auto-scroll keeps the highlight in the upper third of the view; in paginated mode the page turns when the segment moves to the next page.
- Hover a sentence → subtle underline; click → **Read from here** (one click starts audio at that sentence). Right-click: Read from here · Copy · Bookmark · Highlight (yellow/green/blue/pink) · Add note.
- Bottom of page: thin progress bar for the book with chapter tick marks; hover shows chapter name; text "Chapter 4 of 23 · 12 min left in chapter".
- Images, headings, italics, block quotes from the EPUB are kept (see rendering below); images are skipped by TTS.

**3. Mini player** (docked at the bottom of the reader, always visible while audio is active)
- Left: cover thumbnail + chapter + current sentence preview (one line).
- Centre: ⏮ previous sentence · ⏪ 15 s · **▶/⏸** (large) · ⏩ 15 s · ⏭ next sentence; below, a chapter scrubber with two layers: played (accent) and **generated-ahead** (lighter), like video buffering. Elapsed / remaining time.
- Right: speed chip (`1.0×`, click cycles 0.75 / 1 / 1.25 / 1.5 / 2, menu for 0.5–3 in 0.05 steps), voice chip (avatar + name), sleep timer (15 / 30 / 45 / 60 min, end of chapter), follow-along toggle, expand.
- States: idle · loading model (spinner + "Loading Howard…") · buffering (pulsing play button + "Preparing audio…") · playing · paused · error (inline message + Retry / switch to Nara).
- Expanded "Now playing" view (optional, for listening without reading): big cover, chapter list, the current sentence in large type, same controls.

**4. Contents drawer** (slides in from the left, pinnable)
- Tabs: **Chapters** (nested TOC, current chapter highlighted, per-chapter duration estimate and export status icon: none / queued / % / ✓), **Bookmarks & highlights** (with notes, click to jump), **Search** (results with context snippet, Burmese-aware matching: NFC + optional ignore-diacritics).

**5. Appearance popover (Aa)**
- Font: Padauk, Noto Sans Myanmar, Noto Serif Myanmar, Myanmar Text (Windows), Pyidaungsu (if installed), "Publisher's font".
- Size slider (14–32 px), line height (1.6–2.4, default **2.0** for Myanmar), paragraph spacing, margins (narrow / normal / wide), justify on/off.
- Themes: **Light**, **Paper** (warm sepia), **Dusk** (grey), **Night** (dark), **Black** (OLED); follows OS dark mode unless overridden. Highlight colour adapts per theme so contrast stays ≥ 4.5:1.
- Layout: Scroll · One page · Two pages.

**6. Voice popover**
- Model segmented control: **Nara Mini** (fast · Burmese only) / **Howard** (natural · Burmese + English). If a model isn't downloaded, the control shows "Download (920 MB)" inline.
- Voice list with ▶ preview buttons (preview sentence from the current page). Howard: presets + **Add my voice…** (record 10 s from microphone or pick a file; trims and normalizes).
- Speed slider, "Pause between paragraphs" (short / normal / long), English words (Nara only): skip / spell letters.

**7. Export sheet**
- Scope: **This chapter** · **Whole book** · **Chapters…** (range picker).
- Output: One MP3 per chapter (folder) · One MP3 with chapter markers · both. Quality: 64 / 96 / 128 kbps. Voice: uses current, changeable here.
- Shows estimate before start: "23 chapters · ~7 h 40 min audio · ~2 h 10 min to generate on this Mac · ~330 MB".
- Start → the sheet closes; progress lives in a **status pill** in the top bar (circular % + count) and in the Contents drawer per chapter. Pill menu: Pause · Cancel · Show folder. System notification when done.

**8. Voices & Models (Settings)**
- One card per model: name, short description, size, speed class measured on this machine after first use ("~3× real time"), license; buttons Download / Cancel / Delete / Set as default. Download shows file-by-file progress, speed, ETA; resumes after restart.
- Howard GGUF card: Quality choice Q8_0 (better) / Q4_K_M (smaller). Nara card: tick the voices to download.
- Disk usage total + "Open models folder".

**9. First run (onboarding)** — 3 steps, skippable: Welcome (what the app does) → Choose a voice model (two cards with ▶ sample audio streamed from a small bundled clip, recommended badge based on hardware: Apple silicon → Howard, otherwise Nara) → Add your first book (drop zone). Download continues in the background while the user imports.

### Interaction details
- **Keyboard:** Space play/pause · ←/→ previous/next sentence · Shift+←/→ previous/next paragraph · ⌘/Ctrl+←/→ previous/next chapter · [ / ] speed −/+ · ⌘/Ctrl+F search · ⌘/Ctrl+T contents · ⌘/Ctrl+B bookmark · ⌘/Ctrl+E export · F focus mode · Esc exit focus / close drawer. Shortcut sheet with `?`.
- **Media keys and OS integration:** play/pause/next from keyboard media keys and the OS now-playing widget — macOS `MPNowPlayingInfoCenter` (pyobjc), Windows SMTC (`winsdk`), Linux MPRIS (D-Bus). Cover + chapter shown there.
- **Background listening:** closing the reader window while playing keeps audio going with the mini player in a small floating window / tray menu (setting).
- **Motion:** 150–250 ms ease-out for drawers, popovers, highlight moves; respects OS "reduce motion".
- **Accessibility:** every control has an accessible name (Qt `accessibleName`), full keyboard navigation, focus rings visible, UI scale follows OS, minimum contrast 4.5:1 in all themes, highlight never relies on colour alone (also a left bar marker).
- **Errors:** inline and specific ("Howard needs 1.3 GB free disk space — 0.8 GB available"), with one clear action. No modal dialogs for non-blocking problems.

### Visual design system (tokens in `ui/theme.py`, applied via QML / QSS)
- **Type:** UI — system font (SF Pro / Segoe UI / Cantarell) with Noto Sans Myanmar fallback, 13 px base; reading — per Appearance. Scale 12 / 13 / 15 / 18 / 22 / 28.
- **Spacing:** 4-pt grid (4, 8, 12, 16, 24, 32, 48). Radius: 6 (controls), 10 (cards, popovers), 16 (sheets).
- **Colour:** neutral surfaces, one accent (deep teal `#1F6F78`, a nod to the old Myanmar manuscript palette), highlight = accent at 18 % (light) / 30 % (dark). Semantic: success, warning, danger. Themes define `bg`, `surface`, `text`, `text-muted`, `border`, `accent`, `highlight`.
- **Icons:** one consistent outline set (Lucide or Phosphor, bundled SVG, MIT).
- **App icon:** palm-leaf book (ပေစာ) + sound wave.

### UI technology
- **PySide6 with Qt Quick (QML)** for the shell (library grid, drawers, popovers, player, animations) — much easier to make polished and animated than Qt Widgets. Python exposes models (`QAbstractListModel` for books/chapters/voices) and a `ReaderController` `QObject` with properties/signals.
- **Book page rendered with Qt WebEngine** (`WebEngineView` in QML): shows the EPUB's own XHTML/CSS and images, correct Myanmar shaping (HarfBuzz), CSS columns for pagination, and our theme/typography injected as a user stylesheet. Highlight + "Read from here" via a small injected JS bridge (`QWebChannel`):
  - When a chapter loads, JS walks the DOM text nodes in the same order as the Python HTML→text extractor and wraps each segment's range in `<span data-seg="n">` (by character offsets from §4). Unit test: the two extractions must give identical text for every fixture EPUB.
  - JS → Python: `segmentClicked(n)`, `visibleRangeChanged(first, last)`; Python → JS: `setCurrent(n)`, `scrollTo(n)`, `applyTheme(json)`.
- Fallback if WebEngine is unavailable or too heavy for a build (it adds ~150 MB): a plain-text QML `TextEdit` view of our extracted paragraphs, same highlight API. Decide after measuring bundle size in phase 6.
- Book page content is sandboxed: JavaScript from the EPUB itself is disabled, remote resources blocked, only `epub://` scheme served from the zip.

## 6. Package layout

```
sarphat/
  __main__.py            # python -m sarphat
  app.py                 # QApplication, main window wiring
  settings.py            # active model/voice, export options (JSON)
  epub/zip_book.py       # EPUBBook port (+ HTML → text, cover)
  library.py             # Library / BookRecord
  text/splitter.py       # PassageSplitter port, per-model limits
  text/burmese_words.py  # ICU or syllable-regex boundaries
  text/normalize.py      # NFC, Zawgyi → Unicode
  tts/catalog.py         # ModelSpec for Howard, Nara
  tts/download.py        # snapshot_download w/ progress, cancel, verify, delete
  tts/base.py            # TTSEngine, Voice, create_engine
  tts/howard_mlx.py
  tts/howard_gguf.py     # qwentts.cpp CLI → binding
  tts/nara_onnx.py
  tts/nara_frontend/     # vendored from YeeNyunn/nara-mini-v1 (Apache-2.0 + NOTICE)
  tts/worker.py          # single inference worker (thread or subprocess) + priority queue + cancel
  audio/player.py        # SegmentPlayer (sounddevice + audiotsm)
  audio/export.py        # join, MP3 (lameenc), ID3 + CHAP (mutagen), WAV
  reader.py              # ReaderModel state machine
  exporter.py            # chapter / whole-book export job queue with resume
  ui/theme.py            # design tokens, 5 reading themes
  ui/controllers.py      # ReaderController, LibraryModel, VoiceModel… (QObject / QAbstractListModel)
  ui/qml/                # Library, Reader, MiniPlayer, ContentsDrawer, popovers, ExportSheet, Settings, Onboarding
  ui/web/reader.js       # segment wrapping + highlight + click bridge (QWebChannel)
  ui/web/reader.css      # base book stylesheet + theme variables
  ui/epub_scheme.py      # epub:// URL scheme handler serving files from the zip (sandboxed)
  ui/os_media.py         # media keys / now-playing: MPNowPlayingInfoCenter, SMTC, MPRIS
  i18n/                  # sarphat_my.ts, sarphat_en.ts
tests/
  test_splitter.py       # golden cases incl. per-model limits
  test_epub.py           # sample EPUB 2 + EPUB 3 fixtures
  test_catalog.py        # file globs resolve against pinned revisions
  test_export.py         # pauses, ID3, CHAP frames, resume
  test_engines.py        # smoke test per installed backend (skipped if model absent)
  test_dom_alignment.py  # JS DOM text extraction == Python extraction for every fixture (headless WebEngine)
```

## 7. Phases

1. **Core, no UI (1 wk)** — EPUB parser, library, splitter. Golden tests: dump the Swift `PassageSplitter.split` output for a corpus of Burmese/English paragraphs and require the Python port to match (differences only where NLTokenizer vs ICU disagree, reviewed by hand).
2. **Catalog, downloader, Nara + Howard MLX engines + CLI (1 wk)** — `catalog.py`, `download.py`; Nara ONNX engine (cross-platform from day one) and Howard MLX engine. CLI: `python -m sarphat models list|download|remove`, `speak "…" --model nara-mini-v1 --voice shoon -o out.wav`, `export book.epub --chapters 1-3|all --out dir/ [--single-file]`.
3. **Howard GGUF (3–5 days)** — build pinned `qwentts.cpp` for Metal/CUDA/Vulkan/CPU, subprocess engine, then binding. Validate against MLX.
4. **Player + reader model (1 wk)** — gapless playback, pause/resume, speed, generate-ahead buffering.
5. **UI (3 wk)** — following §5a. Week 1: design tokens, QML shell, Library, WebEngine reader page with themes/typography and the segment highlight bridge. Week 2: mini player, contents drawer (chapters / bookmarks / search), Voice + Appearance popovers, keyboard shortcuts. Week 3: Export sheet + status pill, Settings › Voices & Models, onboarding, media keys / now-playing, Burmese translation, accessibility pass. Usability check with 3–5 Burmese readers at the end of week 2.
6. **Packaging & CI (1 wk)** — GitHub Actions matrix (macos-14 arm64, windows-latest, ubuntu-latest): tests + PyInstaller builds; bundle Myanmar font, `qwentts.cpp` binary; first-run model picker.
7. **Retire Swift** — keep the Xcode project on a branch/tag (`swift-final`) until Python reaches parity, then remove it from `main`.

## 8. Risks / open questions

- **qwentts.cpp is a young project:** pin the commit Howard's GGUFs were converted with; a newer runtime may change tensor layouts. Keep the subprocess path as a fallback if the binding is unstable.
- **CPU speed for Howard:** 0.6B talker + codec on CPU may be slower than real time on low-end machines; buffering helps, and Nara Mini is the fast fallback we suggest when RTF > 1.
- **Burmese word boundaries without NLTokenizer:** ICU's results may differ slightly; the splitter prefers ။/၊/particles anyway, so word boundaries only matter for over-long sentences.
- **Myanmar font rendering on Windows/Linux:** bundle and set a Unicode Myanmar font; detect Zawgyi-encoded EPUBs and convert.
- **Crash isolation:** native crashes (MLX/GGML/ORT) would kill the UI. Move the TTS worker into a subprocess if crashes show up (`multiprocessing` with shared-memory audio return).
- **WebEngine size and DOM alignment:** Qt WebEngine adds ~150 MB to builds, and the DOM-walk must match the Python text extraction exactly or highlights drift; covered by `test_dom_alignment.py`, with the plain-text view as fallback.
- **Different voices per model:** a voice chosen for one model doesn't exist in another; on model switch, fall back to that model's default voice and tell the user.
- **Licensing:** both models are Apache-2.0. Nara Mini requires its NOTICE/attribution to be shown when redistributed; we download rather than redistribute weights, but we do vendor its frontend code, so include `NOTICE`. LAME (via `lameenc`) is LGPL — fine as a dynamically linked wheel. eSpeak NG (GPL-3) is avoided by running Nara Burmese-only (§3.4).
