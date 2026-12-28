# TinyWhisper

Lightweight native Whisper-style voice dictation app for **macOS** and **Windows** powered by [`tinyasr`](https://github.com/dkaraush/tinyasr). Runs 100% on-device with live streaming transcription, automatic language identification, and one-keystroke pasting into any app.

## Features

- **Native Desktop UI**:
  - **macOS**: Menu bar app (`LSUIElement`) built directly with `objc2` / AppKit.
  - **Windows**: System tray app built directly with Win32 (`windows-sys`), with a non-activating floating HUD and native settings window.
- **Floating Live HUD**: Translucent overlay showing live audio waveform bars, detected language, and streaming transcript.
- **Flexible Global Hotkeys**:
  - **Toggle Dictation**: `⌥ Space` / `Alt + Space` (default), `⌃ Space` / `Ctrl + Space`, `⌘⇧ Space` / `Ctrl + Shift + Space`, or Disabled.
  - **Hold-to-Talk**: `Right ⌥` / `Right Alt` (default), `Right ⌘` / `Right Ctrl`, `Fn` / `Right Shift`, or Disabled.
  - **Cancel**: `Esc` cancels an active recording; pressing another key during Hold-to-Talk aborts dictation so normal modifier shortcuts keep working.
- **On-Device Multilingual ASR**:
  - 38 downloadable INT4 quantized model packs (~29–38 MB each) from [TelegramMessenger/TinyASR](https://huggingface.co/TelegramMessenger/TinyASR), starting with `en-ru-uk` by default.
  - Built-in Silero VAD, `tinylid` automatic language detection (`Auto`), and `tinypar` automatic paragraphing.
- **Auto-Paste & History**: Automatically copies and pastes recognized text (`⌘V` / `Ctrl+V`), with optional clipboard restoration, audio input device selection, sound feedback, and local history of the last 30 dictations.

## Requirements

- **macOS**: macOS 13.0 or later + Microphone & Accessibility permissions (prompted/configured on first use)
- **Windows**: Windows 10/11 (x64)
- **Building from source**: Rust toolchain (edition 2024)

## Download (GitHub Releases)

Prebuilt archives are published on the **Releases** page whenever a `v*` tag is pushed (via `.github/workflows/release.yml`):
- **macOS**: `TinyWhisper-macos-arm64.dmg` / `TinyWhisper-macos-arm64.zip`
- **Windows**: `TinyWhisper-windows-x64.zip`

> **macOS note:** Release builds are ad-hoc signed without an Apple Developer ID certificate. If macOS blocks launching after downloading from a browser, remove the quarantine attribute once:
>
> ```bash
> xattr -cr /Applications/TinyWhisper.app
> ```

## Building from Source

Run unit tests:

```bash
cargo test
```

Build the release binary and ad-hoc signed `TinyWhisper.app` bundle:

```bash
./scripts/bundle.sh
```

The bundle will be created at `./TinyWhisper.app`. Move it to `/Applications` or launch it directly:

```bash
open ./TinyWhisper.app
```

## Data & Models Location

Models, configuration, and local dictation history are stored in:
- **macOS**: `~/Library/Application Support/TinyWhisper/`
- **Windows**: `%APPDATA%\TinyWhisper\`

On first launch, TinyWhisper automatically downloads the support files (`silero_vad.onnx`, `tinylid.bin`, `tinypar.tpar`) and the default `en-ru-uk.tzf` model.

## Project Structure

- `src/main.rs` — Controller loop, recording lifecycle, and background tasks
- `src/asr.rs` — Streaming and second-pass `tinyasr` / `tinylid` integration
- `src/audio.rs` — `cpal` microphone capture and resampling to 16 kHz mono
- `src/config.rs` — Cross-platform configuration and local history storage
- `src/models.rs` — 38-pack model catalog and Hugging Face downloader
- `src/ui_types.rs` — Shared UI events, commands, and snapshot types
- `src/platform/macos/` — AppKit UI, `CGEventTap` hotkeys, and `NSPasteboard` paste
- `src/platform/windows/` — Win32 tray/HUD/settings UI, `WH_KEYBOARD_LL` hotkeys, and `SendInput` paste
- `vendor/tinyasr` — Vendored [`tinyasr`](https://github.com/dkaraush/tinyasr) engine
- `scripts/bundle.sh` — macOS release build and `.app` bundler

## License

Licensed under the **GNU General Public License v3.0 or later** (`GPL-3.0-or-later`). See [LICENSE](LICENSE) and [vendor/tinyasr/LICENSE](vendor/tinyasr/LICENSE).
