<p align="center">
  <img src="assets/logo.png" width="132" alt="Green Voice Logo" />
</p>

<h1 align="center">Green Voice</h1>

<p align="center">
  <strong>100% Offline, All-in-One Speech-to-Text, Live Studio, Course Library & System-Wide Dictation</strong><br/>
  تبدیل گفتار به متن کاملاً آفلاین، کتابخانه جزوه و پوشه‌بندی داخلی، استودیو زنده و تایپ سراسری برای ویندوز، مک و اندروید
</p>

<p align="center">
  <a href="https://github.com/irjavad/GreenVoice/releases/latest">
    <img src="https://img.shields.io/badge/Download-Latest%20Release-22C55E?style=for-the-badge" alt="Download Latest Release" />
  </a>
  <a href="https://t.me/GreenTunnel">
    <img src="https://img.shields.io/badge/Telegram-GreenTunnel-229ED9?style=for-the-badge&logo=telegram&logoColor=white" alt="Telegram GreenTunnel" />
  </a>
  <img src="https://img.shields.io/badge/Offline-100%25%20Bundled-111827?style=for-the-badge" alt="100% Offline" />
  <img src="https://img.shields.io/badge/Themes-10%20Palettes-FACC15?style=for-the-badge" alt="10 Themes" />
</p>

---

## Download / دانلود نسخه آماده (All-in-One Offline)

All installers include **all 7 AI models** and **built-in media decoders** — no Python, no FFmpeg installation, and no internet connection required after install.

همه فایل‌های نصبی شامل **هر ۷ مدل هوش مصنوعی** و **دیکدر داخلی صوت و ویدیو** هستند؛ پس از نصب، بدون نیاز به اینترنت، پایتون یا نصب FFmpeg از ثانیه اول آماده کارند.

| Platform / سیستم‌عامل | File in [Latest Release](https://github.com/irjavad/GreenVoice/releases/latest) | Highlights / امکانات کلیدی |
| :--- | :--- | :--- |
| **Windows (64-bit)** | `Green.Voice_*_x64-setup.exe` | Native Tauri app, System Tray, 60fps floating pill HUD, custom global hotkey, Paste Mode, WASAPI system audio, Built-in Library |
| **macOS (Apple Silicon M1–M4)** | `Green.Voice_*_aarch64.dmg` | Native ARM64 app, Menu Bar tray, draggable floating HUD, global hotkey, ScreenCaptureKit system audio (macOS 13+), Built-in Library |
| **macOS (Intel)** | `Green.Voice_*_x64.dmg` | Native Intel x64 build with all bundled models, ScreenCaptureKit system audio, floating HUD, hotkey & Built-in Library |
| **Android (ARM64, Android 8+)** | `GreenVoice-*-Android-arm64.apk` | Live studio, audio/video & **Telegram Share** (`MediaCodec`), CAM++ diarization, **Floating Bubble v2 + Quick Tile**, Built-in Library |

---

## macOS Installation Guide / راهنمای نصب در مک‌بوک (مهم)

1. **Choose the right DMG / انتخاب فایل درست:**
   - Apple Silicon (**M1 / M2 / M3 / M4**, including MacBook Air M-series): download **`Green.Voice_*_aarch64.dmg`**.
   - Older Intel Macs: download **`Green.Voice_*_x64.dmg`**.
2. **Drag to Applications:** Open the `.dmg` and drag **Green Voice** into your **Applications** folder.
3. **Remove macOS Gatekeeper quarantine (one-time command):** Because Green Voice is open-source and not commercially notarized by Apple, macOS may show *"Green Voice is damaged and can't be opened"* or refuse to open it. Open **Terminal** once and run:
   ```bash
   xattr -cr "/Applications/Green Voice.app"
   ```
   *(این دستور فقط یک‌بار بعد از نصب لازم است تا macOS بدون خطا برنامه را اجرا کند.)*
4. **Grant permissions on first use:** Allow **Microphone** when prompted. For system-wide typing and capturing online class/video audio, open **Settings → macOS Permissions** inside Green Voice and enable **Accessibility** and **Screen & System Audio Recording**.

---

## Windows & Android First-Run Notes / نکات نصب ویندوز و اندروید

- **Windows:** On first launch, Windows SmartScreen may show a warning because the installer is unsigned — click **More info → Run anyway**. Closing the main window minimizes Green Voice to the System Tray so your global hotkey stays active.
- **Android:** Enable **Install unknown apps** to install the `.apk`. On first launch, bundled offline models unpack once into internal storage (~3–5 seconds). To show the Floating Bubble over Telegram/WhatsApp, allow **Display over other apps** when prompted.

---

## Features / امکانات اصلی

- **100% Offline & Ready Out-of-the-Box:** Quantized INT4 Zipformer models (`fa`, `en-fa`, `en`), `Silero VAD`, `TinyPar`, `TinyLID`, and cached `3D-Speaker CAM++` neural diarization running natively in Rust.
- **Built-in Course & Project Library (Optional):** Organize transcribed lectures and meetings into color-coded folders with real `.txt` and `.srt` files on disk, edit transcripts in-app, **rename speakers in one click** (`[گوینده 1]` → `[استاد]`), search across all folders offline, link folder-specific **Hotwords**, and merge multiple sessions into a single `.txt` or `.md` booklet.
- **Long Audio, Video & Telegram Voices:** Constant-memory streaming with Drag & Drop (desktop), direct Telegram/WhatsApp Share (Android), accurate duration progress bars, and balanced RTL `.srt` subtitles.
- **10 Neobrutalism Themes & Bundled Vazirmatn Font:** 5 curated color palettes (Emerald, Terracotta, Cobalt, Amber, Violet) in both Light & Dark modes across Windows, macOS, and Android.
- **System-Wide Dictation & Floating Controls:** Customizable global hotkey + fast Clipboard Paste Mode + floating pill HUD on desktop; Floating Bubble v2 with edge-snap, live preview, and result card on Android (without replacing your phone keyboard).

---

## Architecture / ساختار پروژه

```text
GreenVoice/
├── crates/
│   ├── tinyasr/          # Vendored INT4 Zipformer ASR engine (Apache-2.0)
│   ├── gv-core/          # Shared Rust core (models, Symphonia, CAM++, themes, file-based Library)
│   └── gv-android/       # Rust JNI bridge exposing ASR, diarization & Library to Android (arm64-v8a)
├── desktop/
│   ├── ui/               # Shared Neobrutalism UI (Vazirmatn font, 10 themes, Library, macOS HUD)
│   └── src-tauri/        # Tauri v2 backend (Info.plist, Win32 HUD/WASAPI, macOS ScreenCaptureKit)
├── android/              # Native Kotlin Android app (Live Studio, MediaCodec, Library, Floating Bubble v2)
└── .github/workflows/
    ├── release.yml       # Automated Windows & macOS All-in-One builds
    └── android.yml       # Automated Android All-in-One signed APK build
```

---

<p align="center">
  <strong>Created by Javad</strong> · Telegram Channel: <a href="https://t.me/GreenTunnel">GreenTunnel</a>
</p>