<p align="center">
  <img src="assets/logo.png" width="128" alt="Green Voice Logo" />
</p>

<h1 align="center">Green Voice</h1>

<p align="center">
  <strong>Offline, lightweight, multilingual speech-to-text, live studio & system-wide dictation app with Neobrutalism UI.</strong><br/>
  Powered by quantized INT4 Zipformer models (~35 MB per language) for Windows, macOS, and Android.
</p>

---

## Features

- **100% Offline & Tiny Footprint:** ~34 MB per language (Persian `fa`, Bilingual `en-fa`, English `en`) with ~120 MB RAM usage.
- **Long Audio & Video Files (5+ Hours):** Constant-memory chunked streaming with built-in Rust decoder (`Symphonia`), automatic punctuation, paragraphing, and `.srt` subtitle export.
- **Live Studio:** Real-time transcription from microphone or system audio (online classes, meetings, videos) with optional speaker diarization (`CAM++`).
- **System-Wide Dictation:** Global customizable hotkey + smooth draggable floating pill HUD that types directly into any app without stealing focus (and Voice Keyboard / IME on Android).
- **In-App Model Manager:** Download only the languages you need once, then work completely offline.

## Architecture

```text
GreenVoice/
├── crates/
│   ├── tinyasr/     # Vendored INT4 ASR engine (Apache-2.0, upstream: dkaraush/tinyasr)
│   └── gv-core/     # Shared cross-platform Rust core (models, decoder, diarization, engine)
├── desktop/         # Tauri v2 desktop app (Windows & macOS) — Phase 2
└── android/         # Android app + Voice Keyboard IME — Phase 3
```

## License

Licensed under the **Apache License 2.0**. Speech recognition engine and models are based on [dkaraush/tinyasr](https://github.com/dkaraush/tinyasr) and [3D-Speaker CAM++](https://github.com/k2-fsa/sherpa-onnx).

---

**Created by Javad** — Telegram Channel: [GreenTunnel](https://t.me/GreenTunnel)
