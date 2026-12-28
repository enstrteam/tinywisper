# TinyWisper

Lightweight native macOS menu-bar voice dictation app powered by [`tinyasr`](https://github.com/dkaraush/tinyasr). Runs 100% on-device with live streaming transcription, automatic language identification, and one-keystroke pasting into any app.

## Features

- **Native macOS UI**: Menu bar app (`LSUIElement`) built directly with `objc2` / AppKit — no Electron or webview overhead.
- **Floating Live HUD**: Translucent overlay showing live audio waveform bars, detected language, and streaming transcript.
- **Flexible Global Hotkeys**:
  - **Toggle Dictation**: `⌥ Space` (default), `⌃ Space`, `⌘⇧ Space`, or Disabled.
  - **Hold-to-Talk**: `Right ⌥` (default), `Right ⌘`, `Fn / 🌐 Globe`, or Disabled.
  - **Cancel**: `Esc` cancels an active recording; pressing another key during Hold-to-Talk aborts dictation so normal modifier shortcuts keep working.
- **On-Device Multilingual ASR**:
  - 38 downloadable INT4 quantized model packs (~29–38 MB each) from [TelegramMessenger/TinyASR](https://huggingface.co/TelegramMessenger/TinyASR), starting with `en-ru-uk` by default.
  - Built-in Silero VAD, `tinylid` automatic language detection (`Auto`), and `tinypar` automatic paragraphing.
- **Auto-Paste & History**: Automatically copies and pastes recognized text (`⌘V`), with optional clipboard restoration, audio input device selection, sound feedback, and local history of the last 30 dictations.

## Requirements

- macOS 13.0 or later
- Rust toolchain (edition 2024, only needed when building from source)
- macOS permissions (prompted/configured on first use):
  - **Microphone**: required for audio capture
  - **Accessibility**: required for global hotkeys (`CGEventTap`) and auto-paste (`⌘V`)

## Download (GitHub Releases)

Prebuilt `TinyWisper.app` archives (`.zip` and `.dmg`) are published on the **Releases** page whenever a `v*` tag is pushed (via `.github/workflows/release.yml`).

> **Note:** Release builds are ad-hoc signed without an Apple Developer ID certificate. If macOS blocks launching after downloading from a browser, remove the quarantine attribute once:
>
> ```bash
> xattr -cr /Applications/TinyWisper.app
> ```

## Building from Source

Run unit tests:

```bash
cargo test
```

Build the release binary and ad-hoc signed `TinyWisper.app` bundle:

```bash
./scripts/bundle.sh
```

The bundle will be created at `./TinyWisper.app`. Move it to `/Applications` or launch it directly:

```bash
open ./TinyWisper.app
```

## Data & Models Location

Models, configuration, and local dictation history are stored in:

```text
~/Library/Application Support/TinyWisper/
├── config.json
├── history.json
└── models/
```

On first launch, TinyWisper automatically downloads the support files (`silero_vad.onnx`, `tinylid.bin`, `tinypar.tpar`) and the default `en-ru-uk.tzf` model.

## Project Structure

- `src/main.rs` — Controller loop, recording lifecycle, and background tasks
- `src/asr.rs` — Streaming and second-pass `tinyasr` / `tinylid` integration
- `src/audio.rs` — `cpal` microphone capture and resampling to 16 kHz mono
- `src/hotkey.rs` — Global `CGEventTap` listener and Accessibility trust checks
- `src/models.rs` — 38-pack model catalog and Hugging Face downloader
- `src/paste.rs` — Clipboard management and `⌘V` event synthesis
- `src/ui.rs` — Native AppKit status item, floating HUD, and settings window
- `vendor/tinyasr` — Vendored [`tinyasr`](https://github.com/dkaraush/tinyasr) engine
- `scripts/bundle.sh` — Release build and `.app` bundler

## License

Licensed under the **GNU General Public License v3.0 or later** (`GPL-3.0-or-later`). See [LICENSE](LICENSE) and [vendor/tinyasr/LICENSE](vendor/tinyasr/LICENSE).
