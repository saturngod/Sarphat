# Sarphat

Read EPUB books aloud in Burmese and export them as MP3 audiobooks. Runs on macOS, Windows and Linux. The voice models run locally after a one-time download.

Sarphat is the cross-platform Python port of the SwiftUI app SagarGyi (see [PYTHON_PORT_PLAN.md](PYTHON_PORT_PLAN.md)).

- **Read along:** the sentence being spoken is highlighted on the book page, which follows the audio.
- **Two voice models:**
  - **Nara Mini v1** (ONNX, fast on any CPU, Burmese only, 4 voices)
  - **Howard 0.6B** (natural voice, Burmese + English, voice cloning). It runs on MLX on Apple Silicon or GGUF via qwentts.cpp elsewhere.
- **Export:** a chapter, a range or the whole book, as one MP3 per chapter or as a single MP3 with chapter markers. ID3 tags and cover art are included.
- Library, bookmarks and highlights, search, sleep timer, speed control, themes, Burmese UI, keyboard shortcuts, media keys.

## Install from source

Requires Python 3.12 and [uv](https://docs.astral.sh/uv/).

```bash
uv sync --extra ui --extra mlx
```

```bash
uv run sarphat
```

`--extra mlx` installs only on Apple Silicon. On Linux, install PortAudio first: `sudo apt install libportaudio2`.

Optional extras:

- **Howard GGUF** (Windows/Linux, or macOS without MLX): build the pinned qwentts.cpp CLI into `bin/`. This needs CMake and a C++ compiler; `--gpu` takes `metal`, `cuda`, `vulkan` or `cpu`.

  ```bash
  uv run python scripts/build_qwentts.py --gpu auto
  ```

- **Zawgyi conversion:** `--extra icu` (PyICU) converts Zawgyi-encoded books to Unicode. It also gives better Burmese word breaks.

## Command line

```bash
uv run sarphat models list
uv run sarphat models download nara-mini-v1 --voices shoon
uv run sarphat models download howard-0.6b --backend gguf --quant Q4_K_M
uv run sarphat speak "မင်္ဂလာပါ။" -o hello.mp3 --model nara-mini-v1
uv run sarphat export book.epub --chapters 1-3 --single-file --bitrate 96
uv run sarphat split "ပထမဝါကျ။ ဒုတိယဝါကျ။"   # show how text is split into spoken segments
```

Set `SARPHAT_HOME` to keep the library, models and settings somewhere other than the default per-user data folder. Set `SARPHAT_BACKEND` (`onnx`, `mlx` or `gguf`) to force an engine.

## Development

```bash
uv run pytest                                   # unit, golden (vs Swift) and DOM-alignment tests
uv run python scripts/update_translations.py    # re-extract strings, compile sarphat/i18n/*.qm
uv run python scripts/make_icon.py              # redraw the app icon
uv run python scripts/make_platform_icons.py    # icon.ico / icon.icns for packaging
```

| Path | What |
|---|---|
| `sarphat/epub/` | EPUB 2/3 parsing (OPF, NCX/nav, spine → chapters) |
| `sarphat/text/` | Unicode/Zawgyi normalization, Burmese word breaks, the passage splitter |
| `sarphat/tts/` | model catalog, resumable verified downloads, Nara ONNX, Howard MLX and GGUF engines, single TTS worker |
| `sarphat/audio/` | segment player (WSOLA time-stretch), WAV/MP3 writing, ID3 chapters, voice clips |
| `sarphat/reader.py`, `exporter.py` | read-along buffering by measured real-time factor; background export with segment cache |
| `sarphat/ui/` | PySide6/QML shell; book pages in Qt WebEngine through an `epub://` scheme with `reader.js` highlighting |

### Translations

The UI is in English and Burmese. Strings live in `sarphat/i18n/sarphat_my.ts`. After changing UI text, run `scripts/update_translations.py`, then translate the strings it marks "unfinished" with `pyside6-linguist`.

## Packaging

```bash
uv run python scripts/build_qwentts.py --gpu auto   # optional, bundles Howard GGUF
uv run pyinstaller packaging/sarphat.spec --noconfirm
```

This produces `dist/Sarphat.app` on macOS and `dist/Sarphat/` on Windows and Linux. Models are not bundled; they download on first run.

The macOS build is about 1 GB, mostly Qt WebEngine and the MLX Metal libraries. [CI](.github/workflows/ci.yml) tests and packages on macos-14 (arm64), Windows and Ubuntu, and attaches the builds to a draft release for `v*` tags.

## Retiring the Swift app

Plan step 7:

1. Tag the SagarGyi repository as `swift-final` once Sarphat reaches feature parity.
2. Remove the Xcode project from `main`.

The Swift `PassageSplitter` stays the reference for the golden test (`tests/fixtures/splitter_golden_swift.json`). Two reviewed differences are listed in `tests/test_splitter.py`.

## Licenses

Sarphat is Apache-2.0. Bundled third-party code and assets:

| Component | License |
|---|---|
| Padauk, Noto Sans Myanmar fonts | SIL OFL 1.1 (`sarphat/ui/fonts/`) |
| Nara Mini text frontend | Apache-2.0 with NOTICE (`sarphat/tts/nara_frontend/`) |
| LAME via lameenc | LGPL |
| Qt / PySide6 | LGPL-3 |
| qwentts.cpp | MIT |

The Howard 0.6B and Nara Mini v1 model weights are Apache-2.0. They are downloaded from Hugging Face at pinned revisions, not redistributed.
