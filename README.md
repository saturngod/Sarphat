# Sarphat

Read EPUB books aloud in Burmese and export them as MP3 audiobooks. Runs on macOS, Windows and Linux. The voice models run locally after a one-time download.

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

- **Howard GGUF** (Windows/Linux, or macOS without MLX): build the pinned qwentts.cpp into `bin/`. This needs CMake and a C++ compiler; `--gpu` takes `metal`, `cuda`, `vulkan` or `cpu`.

  ```bash
  uv run python scripts/build_qwentts.py --gpu auto
  ```

  The script builds two programs. `sarphat-tts-server` (source in `native/qwentts/`) loads the model once and keeps it in memory, so each segment only pays for generation. On an M-series Mac a four-sentence test went from RTF 0.68 to 0.33. The stock `qwen-tts` CLI is the fallback: it reloads the model for every segment and is used when the server is missing or fails to start. Set `SARPHAT_GGUF_RESIDENT=0` to force the CLI. `SARPHAT_QWENTTS` and `SARPHAT_QWENTTS_SERVER` point to binaries in other locations.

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
| `native/qwentts/` | `sarphat-tts-server`, the resident qwentts.cpp process that Howard GGUF uses (built by `scripts/build_qwentts.py`) |
| `sarphat/audio/` | segment player (WSOLA time-stretch), WAV/MP3 writing, ID3 chapters, voice clips |
| `sarphat/reader.py`, `exporter.py` | read-along buffering by measured real-time factor; background export with segment cache |
| `sarphat/ui/` | PySide6/QML shell; book pages in Qt WebEngine through an `epub://` scheme with `reader.js` highlighting |

### Translations

The UI is in English and Burmese. Strings live in `sarphat/i18n/sarphat_my.ts`. After changing UI text, run `scripts/update_translations.py`, then translate the strings it marks "unfinished" with `pyside6-linguist`.

## Rust rewrite (branch `rust-rewrite`)

The app is being rewritten in Rust with [GPUI](https://www.gpui.rs) (`rust/`, plan in
[RUST_REWRITE_PLAN.md](RUST_REWRITE_PLAN.md)). It uses the same library, settings, models
and export cache folders as the Python app, so both can be tried on the same data.

```bash
cd rust
cargo run --release -p sarphat-app          # the desktop app
cargo run --release -p sarphat-cli -- --help # sarphat models|speak|export|play|voices|split
cargo test --release --all-targets
```

- Howard GGUF needs the qwentts binaries: `python scripts/build_qwentts.py` (puts them in `./bin`).
- `SARPHAT_HOME=/some/folder` keeps a separate library, settings and models.
- `SARPHAT_SMOKE=1` makes the app open the first book, read it silently, log and quit.
- Package for this machine: `rust/packaging/package.sh macos-arm64` (or `windows-x64`, `linux-x64`, …);
  output in `rust/dist/`. On this branch, `release.yml` builds the Rust packages for a `v*` tag that
  matches the version in `rust/Cargo.toml`.

## Packaging

```bash
uv run python scripts/build_qwentts.py --gpu auto   # optional, bundles Howard GGUF
uv run pyinstaller packaging/sarphat.spec --noconfirm
```

This produces `dist/Sarphat.app` on macOS and `dist/Sarphat/` on Windows and Linux. Models are not bundled; they download on first run.

The macOS build is about 1 GB, mostly Qt WebEngine and the MLX Metal libraries. [CI](.github/workflows/ci.yml) runs the tests on macOS, Windows and Ubuntu for pushes to `main` and pull requests.

### Releases

Pushing a `v*` tag runs [the release workflow](.github/workflows/release.yml), which builds every platform and publishes a GitHub release with the files below. A tag with a hyphen (`v0.2.0-beta.1`) becomes a pre-release.

[`scripts/release.sh`](scripts/release.sh) bumps the version (`pyproject.toml`, `sarphat/__init__.py`, `uv.lock`) and the build number (`__build__`, the macOS `CFBundleVersion`), commits, tags `v<version>` and pushes:

```bash
scripts/release.sh patch      # or minor, major, or an explicit 0.3.0-beta.1
```

`--build N` sets the build number, `--no-push` stops before pushing, `--dry-run` only prints the plan. The release workflow fails if the tag does not match `__version__`.

| Platform | File |
|---|---|
| macOS (Apple Silicon) | `Sarphat-<version>-macos-arm64.dmg`, signed and notarized |
| Windows x64 / ARM64 | `Sarphat-<version>-windows-x64.zip`, `…-windows-arm64.zip` |
| Linux x64 / ARM64 | `Sarphat-<version>-linux-x64.tar.gz`, `…-linux-arm64.tar.gz` |

The version comes from the tag. On Windows ARM64 the Howard GGUF binaries are left out if qwentts.cpp fails to build there.

The macOS DMG is signed with a Developer ID certificate, optionally with a provisioning profile, and notarized. Add these under **Settings > Secrets and variables > Actions**. Without `MACOS_CERTIFICATE_P12` the DMG is built unsigned.

| Name | Kind | Value |
|---|---|---|
| `MACOS_CERTIFICATE_P12` | secret | `base64 -i DeveloperID.p12 \| pbcopy`: the **Developer ID Application** certificate with its private key |
| `MACOS_CERTIFICATE_PASSWORD` | secret | the .p12 export password |
| `MACOS_SIGNING_IDENTITY` | secret, optional | e.g. `Developer ID Application: Your Name (TEAMID)`; found from the certificate if left out |
| `MACOS_PROVISIONING_PROFILE` | secret, optional | `base64 -i Sarphat.provisionprofile \| pbcopy`: a **Developer ID** profile for the app's App ID |
| `APPLE_ID` | secret | the Apple ID email used for notarization |
| `APPLE_APP_SPECIFIC_PASSWORD` | secret | an app-specific password from account.apple.com |
| `APPLE_TEAM_ID` | secret | the 10-character team ID |
| `MACOS_BUNDLE_ID` | variable, optional | the bundle ID, which must match the profile's App ID; defaults to `app.myanmars.sarphat` |

[`scripts/macos_sign.sh`](scripts/macos_sign.sh) embeds the profile as `Contents/embedded.provisionprofile`, adds its application and team identifiers to [`packaging/entitlements.plist`](packaging/entitlements.plist), and signs the bundle inside-out with the hardened runtime.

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
