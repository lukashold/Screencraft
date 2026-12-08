# Screencraft

Ein schlanker, moderner Open-Source Screen-Recorder in **Rust** mit **H.265 / HEVC**, **NVIDIA NVENC** und **AV1** Kompression für extrem kompakte Videodateien.

## Features

- **Modernes Obsidian-Teal Dark UI** mit `eframe` / `egui`, Live-Webcam-Vorschau und interaktivem, skalierbarem Aufnahmerahmen
- **Funktioniert sofort auf jedem PC (x64 & ARM64):**
  - **FFmpeg direkt im Windows-Installer gebündelt** (kein manuelles `winget install` mehr nötig)
  - **Statische Windows-Runtime (`+crt-static`)** – keine Visual-C++-Redistributable erforderlich
  - **Native Audio-Aufnahme (WASAPI / CoreAudio / ALSA über CPAL)** für **Mikrofon UND Systemton (Lautsprecher-Loopback)** gleichzeitig – funktioniert auch mit Umlauten (z. B. `USB-Audiogerät`), ohne „Stereomix“ und inkl. Pause/Fortsetzen mit Ton
- **Effiziente Codecs** über FFmpeg:
  - **H.265 / HEVC (`libx265`)** – sehr kleine Dateien bei hoher Bildqualität (Standard)
  - **H.265 / HEVC (`hevc_nvenc`)** – Hardware-beschleunigt auf NVIDIA GPUs (mit automatischem CPU-Fallback auf PCs ohne NVIDIA-GPU)
  - **AV1 (`libsvtav1`)** – maximale Kompression
  - **H.264 / AVC (`libx264`)** – maximale Kompatibilität
- **Live-Aufnahme-Steuerung**: Start, Stopp, Pause/Fortsetzen mit Echtzeit-Timer
- **Multi-Monitor-Erkennung** mit automatischer DPI-Skalierungs-Auflösung via `xcap`
- **Screenshots** im Format WebP, PNG oder JPG
- **Integrierter Datei-Browser** (`Aufnahme`, `Videos`, `Bilder`, `Audios`) mit Abspielen, Ordner öffnen, Löschen
- **Verlustfreier Videoschnitt** per `ffmpeg -c copy` ohne erneutes Kodieren

## Installation ohne SmartScreen-Warnungen

Informationen zur kostenlosen Veröffentlichung im **Microsoft Store (MSIX)** und kostenlosem Open-Source-Code-Signing (**SignPath Foundation**) findest du in [SIGNING.md](SIGNING.md).

## Selbst bauen & starten (Entwicklung)

- **Rust** (stable Toolchain via [rustup.rs](https://rustup.rs/))
- **FFmpeg** (entweder neben `screencraft.exe` oder im `PATH`)

```bash
cargo run --release
```

## Lizenz

MIT
