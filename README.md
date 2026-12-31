<p align="center">
  <img src="assets/logo.png" width="132" alt="Green Voice Logo" />
</p>

<h1 align="center">Green Voice</h1>

<p align="center">
  <strong>100% Offline, All-in-One Speech-to-Text, Live Studio & System-Wide Dictation</strong><br/>
  تبدیل گفتار به متن کاملاً آفلاین، سبک و همه‌کاره برای ویندوز، مک و اندروید
</p>

<p align="center">
  <a href="https://github.com/irjavad/GreenVoice/releases/latest">
    <img src="https://img.shields.io/badge/Download-Latest%20Release-22C55E?style=for-the-badge" alt="Download Latest Release" />
  </a>
  <a href="https://t.me/GreenTunnel">
    <img src="https://img.shields.io/badge/Telegram-GreenTunnel-229ED9?style=for-the-badge&logo=telegram&logoColor=white" alt="Telegram GreenTunnel" />
  </a>
  <img src="https://img.shields.io/badge/Offline-100%25%20Bundled-111827?style=for-the-badge" alt="100% Offline" />
  <img src="https://img.shields.io/badge/License-Apache%202.0-FACC15?style=for-the-badge" alt="Apache 2.0" />
</p>

---

## Download / دانلود نسخه آماده (All-in-One Offline)

All installers include **all 7 AI models** and **built-in media decoders** — no Python, no FFmpeg installation, and no internet connection required after install.

همه فایل‌های نصبی شامل **هر ۷ مدل هوش مصنوعی** و **دیکدر داخلی صوت و ویدیو** هستند؛ پس از نصب، بدون نیاز به اینترنت، پایتون یا نصب FFmpeg از ثانیه اول آماده کارند.

| Platform / سیستم‌عامل | File in [Latest Release](https://github.com/irjavad/GreenVoice/releases/latest) | Highlights / امکانات کلیدی |
| :--- | :--- | :--- |
| **Windows (64-bit)** | `Green Voice_*_x64-setup.exe` | Tauri native app, System Tray, 60fps draggable floating pill HUD, custom global hotkey, WASAPI system audio, CAM++ speaker diarization |
| **macOS (Apple Silicon M1–M4)** | `Green Voice_*_aarch64.dmg` | Native ARM64 app, Menu Bar tray, draggable floating pill HUD, global hotkey, native ScreenCaptureKit system audio (macOS 13+), CAM++ diarization |
| **macOS (Intel)** | `Green Voice_*_x64.dmg` | Native Intel x64 build with all bundled models, ScreenCaptureKit system audio, floating HUD & hotkey |
| **Android (ARM64, Android 8+)** | `GreenVoice-*-Android-arm64.apk` | Live studio, audio/video & **Telegram Share** transcription (`MediaCodec`), CAM++ diarization, **Floating Bubble + Notification + Quick Tile** (no keyboard replacement needed) |

---

## Features / امکانات اصلی

### English
- **100% Offline & Ready Out-of-the-Box:** Ships with quantized INT4 Zipformer models (`fa` Persian, `en-fa` Bilingual, `en` English), `Silero VAD`, `TinyPar` (auto-paragraphing), `TinyLID` (auto language detection), and `3D-Speaker CAM++` (speaker diarization) running natively in Rust.
- **Long Audio & Video Files (5+ Hours):** Constant-memory chunked streaming with built-in Rust (`Symphonia`), bundled `FFmpeg` (desktop), and native `MediaCodec` (Android). Supports MP3, WAV, OGG/Opus (Telegram voices), M4A, AAC, FLAC, MP4, MKV, MOV, and exports `.txt` and `.srt` subtitles.
- **Live Studio (Mic & System Audio):** Real-time transcription for meetings, online classes, podcasts, and videos with live partial previews and optional neural speaker separation (`[گوینده 1]`, `[گوینده 2]`).
- **System-Wide Dictation & Floating Controls:**
  - **Windows & macOS:** Customizable global hotkey (default `Ctrl+G`) + draggable floating pill HUD that types directly into any active app (Telegram, browsers, Word, VS Code) without stealing focus.
  - **Android:** Draggable floating bubble + persistent notification & Quick Settings tile — tap to speak, tap to stop, and text is automatically copied to clipboard so you never have to replace your phone keyboard.
- **Hotword Profiles & Neobrutalism UI:** Custom terminology boosting (Hotwords), light/dark themes, and organized output archives.

### فارسی
- **۱۰۰٪ آفلاین و آماده از لحظه نصب:** هر ۷ مدل (فارسی دقیق، دوزبانه فارسی+انگلیسی، انگلیسی، تشخیص گفتار VAD، پاراگراف‌بندی خودکار، تشخیص خودکار زبان و تشخیص گوینده `CAM++`) داخل فایل نصبی قرار دارند و پس از نصب نیازی به اینترنت یا پایتون نیست.
- **تبدیل فایل صوتی، ویدیویی و ویس تلگرام (تا ۵+ ساعت):** پردازش استریمی با مصرف رم ثابت و خروجی متن (`.txt`) و زیرنویس (`.srt`). روی اندروید می‌توانید ویس تلگرام یا واتساپ را مستقیم به **Green Voice** به اشتراک (Share) بگذارید.
- **استودیو زنده (میکروفون و صدای سیستم):** ضبط و تبدیل زنده صدای میکروفون یا صدای داخلی سیستم (کلاس آنلاین، جلسه و ویدیو) همراه با تفکیک گویندگان.
- **تایپ سراسری و دکمه شناور:**
  - **ویندوز و مک:** کلید میانبر دلخواه (پیش‌فرض `Ctrl+G`) و کپسول شناور قابل جابجایی برای تایپ مستقیم داخل تلگرام، مرورگر، ورد و هر برنامه دیگر + آیکون کنار ساعت (System Tray).
  - **اندروید:** دکمه شناور روی صفحه، کنترل از نوتیفیکیشن و کاشی نوار ابزار بالا (بدون نیاز به تغییر کیبورد اصلی گوشی) با کپی خودکار متن.

---

## First-Run Notes / نکات اولین اجرا

- **Windows:** Because the installer is not commercially code-signed, Windows SmartScreen may show a warning on first launch — click **More info → Run anyway**. Closing the main window minimizes Green Voice to the System Tray so your hotkey stays active.
- **macOS:** On first launch, right-click `Green Voice.app` and choose **Open** (or allow it in *System Settings → Privacy & Security*). For system-wide typing and system audio capture, grant **Accessibility** and **Screen & System Audio Recording** permissions once when prompted.
- **Android:** Enable **Install unknown apps** to install the `.apk`. On first launch, the app unpacks its bundled offline models once into internal storage (~3–5 seconds). To use the Floating Bubble over other apps, enable **Display over other apps** when prompted.

---

## Architecture / ساختار پروژه

```text
GreenVoice/
├── crates/
│   ├── tinyasr/          # Vendored INT4 Zipformer ASR engine (Apache-2.0)
│   ├── gv-core/          # Shared Rust core (models, Symphonia decoder, tract-onnx CAM++, SRT)
│   └── gv-android/       # Rust JNI bridge exposing gv-core to Android (arm64-v8a)
├── desktop/
│   ├── ui/               # Shared Neobrutalism UI (index.html + macOS hud.html)
│   └── src-tauri/        # Tauri v2 desktop backend (Win32 HUD/WASAPI + macOS ScreenCaptureKit)
├── android/              # Native Kotlin Android app (Live Studio, MediaCodec, Floating Bubble, Quick Tile)
└── .github/workflows/
    ├── release.yml       # Automated Windows & macOS All-in-One builds
    └── android.yml       # Automated Android All-in-One signed APK build
```

---

## License & Credits

Licensed under the **Apache License 2.0**.  
Core ASR engine and quantized models are based on [dkaraush/tinyasr](https://github.com/dkaraush/tinyasr), speaker recognition uses [3D-Speaker CAM++](https://github.com/k2-fsa/sherpa-onnx) running natively via `tract-onnx`.

---

<p align="center">
  <strong>Created by Javad</strong> · Telegram Channel: <a href="https://t.me/GreenTunnel">GreenTunnel</a>
</p>