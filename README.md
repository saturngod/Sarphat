# Sarphat

Read EPUB books aloud in Burmese and export them as MP3 audiobooks. Runs on macOS, Windows and Linux. The voice models run locally after a one-time download.

- **Read along:** the sentence being spoken is highlighted on the book page, which follows the audio.
- **Two voice models:**
  - **Nara Mini v1** (ONNX, fast on any CPU, Burmese only, 4 voices)
  - **Howard 0.6B** (natural voice, Burmese + English, voice cloning). It runs on MLX on Apple Silicon or GGUF via qwentts.cpp elsewhere.
- **Export:** a chapter, a range or the whole book, as one MP3 per chapter or as a single MP3 with chapter markers. ID3 tags and cover art are included.
- Library, bookmarks and highlights, search, sleep timer, speed control, themes, Burmese UI, keyboard shortcuts, media keys.

## Build from source

Sarphat is written in Rust with [GPUI](https://www.gpui.rs). It needs a stable Rust toolchain. On Linux, install the system libraries first:

```bash
sudo apt install pkg-config libasound2-dev libdbus-1-dev libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev libvulkan-dev libx11-xcb-dev libxcb1-dev libfontconfig-dev libfreetype-dev
```

```bash
cargo run --release        # the desktop app (or: cargo run -p sarphat)
```

Optional Howard runtimes, built into `bin/` (picked up by the app and bundled by packaging):

- **Howard GGUF** (Windows/Linux, or macOS without MLX): builds the pinned qwentts.cpp. Needs CMake and a C++ compiler; `--gpu` takes `auto`, `metal`, `cuda`, `vulkan` or `cpu`. On Windows, run it from Git Bash.

  ```bash
  scripts/build_qwentts.sh --gpu auto
  ```

  The script builds two programs. `sarphat-tts-server` (source in `native/qwentts/`) loads the model once and keeps it in memory, so each segment only pays for generation. On an M-series Mac a four-sentence test went from RTF 0.68 to 0.33. The stock `qwen-tts` CLI is the fallback: it reloads the model for every segment and is used when the server is missing or fails to start. Set `SARPHAT_GGUF_RESIDENT=0` to force the CLI. `SARPHAT_QWENTTS` and `SARPHAT_QWENTTS_SERVER` point to binaries in other locations.

- **Howard MLX** (Apple silicon, needs Xcode): `scripts/build_mlx_server.sh` builds `sarphat-mlx-server` from `native/mlx/`. `SARPHAT_MLX_SERVER` points to a binary elsewhere.

## Command line

```bash
cargo run --release -p sarphat-cli -- models list
cargo run --release -p sarphat-cli -- models download nara-mini-v1 --voices shoon
cargo run --release -p sarphat-cli -- models download howard-0.6b --backend gguf --quant Q4_K_M
cargo run --release -p sarphat-cli -- speak "မင်္ဂလာပါ။" -o hello.mp3 --model nara-mini-v1
cargo run --release -p sarphat-cli -- export book.epub --chapters 1-3 --single-file --bitrate 96
cargo run --release -p sarphat-cli -- split "ပထမဝါကျ။ ဒုတိယဝါကျ။"   # how text is split into spoken segments
```

Packaged builds ship the same CLI as `sarphat` (`--help` lists `models`, `voices`, `play`, `speak`, `export`, `split`, `epub`).

Set `SARPHAT_HOME` to keep the library, models and settings somewhere other than the default per-user data folder. Set `SARPHAT_BACKEND` (`onnx`, `mlx` or `gguf`) to force an engine. `SARPHAT_NO_ICU=1` uses syllable breaks instead of ICU4X word breaks. `SARPHAT_SMOKE=1` makes the app open the first book, read it silently, log and quit.

## Development

```bash
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --release --workspace --all-targets
```

| Path | What |
|---|---|
| `crates/sarphat-core/` | EPUB 2/3 parsing, Unicode/Zawgyi normalization, Burmese word breaks, the passage splitter, library, settings, model catalog and verified downloads |
| `crates/sarphat-tts/` | Nara ONNX and its text frontend, Howard MLX and GGUF engines, TTS worker, read-along buffering, export, audio player (WSOLA time-stretch), MP3 and ID3 chapters, voice clips |
| `crates/sarphat/` | the GPUI desktop app |
| `crates/sarphat-cli/` | the `sarphat` command line |
| `native/qwentts/` | `sarphat-tts-server`, the resident qwentts.cpp process that Howard GGUF uses (built by `scripts/build_qwentts.sh`) |
| `native/mlx/` | `sarphat-mlx-server`, Howard on MLX (built by `scripts/build_mlx_server.sh`) |
| `packaging/` | `package.sh`, icons, entitlements, Linux `.desktop` file |
| `spikes/` | throwaway Phase 0 spikes from [RUST_REWRITE_PLAN.md](RUST_REWRITE_PLAN.md) |

### Translations

The UI is in English and Burmese. Strings live in `crates/sarphat/assets/i18n/sarphat_my.ts`; edit the `<translation>` of a string there after changing UI text.


## Packaging

```bash
scripts/build_qwentts.sh --gpu auto     # optional, bundles Howard GGUF
scripts/build_mlx_server.sh            # optional, Apple silicon: bundles Howard MLX
packaging/package.sh macos-arm64  # or windows-x64, windows-arm64, linux-x64, linux-arm64
```

Output goes to `dist/`. Models are not bundled; they download on first run. [CI](.github/workflows/ci.yml) runs fmt, clippy, the tests and an unsigned package for every platform on each push to master and pull request; download the packages from the run's Artifacts.

### Releases

Pushing a `v*` tag runs [the same workflow](.github/workflows/ci.yml), which also signs and notarizes the macOS build and publishes a GitHub release with the files below. A tag with a hyphen (`v0.2.0-beta.1`) becomes a pre-release.

[`scripts/release.sh`](scripts/release.sh) bumps the version in `Cargo.toml` (and `Cargo.lock`), commits, tags `v<version>` and pushes. The build number (the macOS `CFBundleVersion`) is the release workflow run number.

```bash
scripts/release.sh patch      # or minor, major, or an explicit 0.3.0-beta.1
```

`--no-push` stops before pushing, `--dry-run` only prints the plan. The release workflow fails if the tag does not match the version in `Cargo.toml`.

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

The Swift `PassageSplitter` stays the reference for the golden test (`crates/sarphat-core/tests/fixtures/splitter_golden_swift.json`). Reviewed differences are listed in `crates/sarphat-core/tests/parity.rs`.

## Licenses

Sarphat is Apache-2.0. Bundled third-party code and assets:

| Component | License |
|---|---|
| Padauk, Noto Sans Myanmar fonts | SIL OFL 1.1 (`crates/sarphat/assets/fonts/`) |
| Zawgyi detector model (myanmar-tools) | Apache-2.0 (`crates/sarphat-core/data/`) |
| Nara Mini text frontend | Apache-2.0 with NOTICE (`crates/sarphat-tts/src/nara/frontend/`) |
| LAME via mp3lame-encoder | LGPL |
| GPUI | Apache-2.0 |
| qwentts.cpp | MIT |

The Howard 0.6B and Nara Mini v1 model weights are Apache-2.0. They are downloaded from Hugging Face at pinned revisions, not redistributed.
