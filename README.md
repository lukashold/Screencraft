# Screencraft

Ein schlanker, schneller Open-Source Screen-Recorder in **Rust** (inspiriert von Bandicam) mit moderner **H.265 / HEVC**, **NVIDIA NVENC** und **AV1** Kompression für extrem kompakte Videodateien.

## Features

- **Bandicam-inspiriertes Dark UI** mit `eframe` / `egui`
- **Effiziente Codecs** über FFmpeg:
  - **H.265 / HEVC (`libx265`)** – sehr kleine Dateien bei hoher Bildqualität (Standard)
  - **H.265 / HEVC (`hevc_nvenc`)** – Hardware-beschleunigt auf NVIDIA GPUs
  - **AV1 (`libsvtav1`)** – maximale Kompression
  - **H.264 / AVC (`libx264`)** – maximale Kompatibilität
- **Live-Aufnahme-Steuerung**: Start, Stopp, Pause/Fortsetzen mit Echtzeit-Timer
- **Multi-Monitor-Erkennung** mit automatischer DPI-Skalierungs-Auflösung via `xcap`
- **Screenshots** im Format WebP, PNG oder JPG
- **Integrierter Datei-Browser** (`Aufnahme`, `Videos`, `Bilder`, `Audios`) mit Abspielen, Ordner öffnen, Löschen
- **Verlustfreier Schnitt (Screencut)** per `ffmpeg -c copy` ohne erneutes Kodieren

## Voraussetzungen

- **Rust** (stable Toolchain via [rustup.rs](https://rustup.rs/))
- **FFmpeg** im `PATH` (unter Windows z. B. per `winget install Gyan.FFmpeg`)

## Bauen & Starten

```bash
cargo run --release
```

## Lizenz

MIT
