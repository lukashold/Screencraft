use crate::recorder::find_ffmpeg;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;

pub const PREVIEW_W: usize = 480;
pub const PREVIEW_H: usize = 270;
pub const THUMB_W: usize = 96;
pub const THUMB_H: usize = 54;
pub const THUMB_COUNT: usize = 12;
pub const WAVEFORM_BINS: usize = 420;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CensorStyle {
    Blur,
    Pixelate,
    BlackBox,
}

impl CensorStyle {
    pub const ALL: [Self; 3] = [Self::Blur, Self::Pixelate, Self::BlackBox];

    pub fn label(self) -> &'static str {
        match self {
            Self::Blur => "Weichzeichnen (Blur)",
            Self::Pixelate => "Verpixeln (Mosaik)",
            Self::BlackBox => "Schwarzer Balken",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::Blur => "Blur",
            Self::Pixelate => "Pixel",
            Self::BlackBox => "Balken",
        }
    }
}

/// Normalisierte Zensur-Box (0.0..=1.0 relativ zur echten Videogröße).
#[derive(Clone, Debug)]
pub struct CensorRegion {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub start_sec: f64,
    pub end_sec: f64,
    pub full_duration: bool,
    pub style: CensorStyle,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AudioMixMode {
    KeepOriginal,
    MuteOriginal,
    MixExtra,
    ReplaceWithExtra,
}

impl AudioMixMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::KeepOriginal => "Originalton behalten",
            Self::MuteOriginal => "Originalton stummschalten",
            Self::MixExtra => "Mit Zusatz-Tonspur mischen",
            Self::ReplaceWithExtra => "Originalton durch Zusatz-Tonspur ersetzen",
        }
    }
}

#[derive(Clone, Debug)]
pub struct VideoMeta {
    pub duration_sec: f64,
    pub width: u32,
    pub height: u32,
    pub has_audio: bool,
}

#[derive(Clone, Debug)]
pub struct ExportRequest {
    pub input_path: PathBuf,
    pub start_sec: f64,
    pub end_sec: f64,
    #[allow(dead_code)]
    pub duration_sec: f64,
    pub video_w: u32,
    pub video_h: u32,
    pub has_original_audio: bool,
    pub censors: Vec<CensorRegion>,
    pub audio_mode: AudioMixMode,
    pub original_volume_pct: u32,
    pub extra_audio_path: Option<PathBuf>,
    pub extra_volume_pct: u32,
}

pub struct LoadedVideoAssets {
    pub path: PathBuf,
    pub meta: VideoMeta,
    pub thumbs_rgba: Vec<Vec<u8>>,
    pub waveform: Vec<f32>,
    pub first_frame_rgba: Option<Vec<u8>>,
}

#[derive(Default)]
pub struct EditorAsyncSlots {
    pub loaded_video: Mutex<Option<Result<LoadedVideoAssets, String>>>,
    pub preview_frame: Mutex<Option<(u64, Vec<u8>)>>,
    pub extra_waveform: Mutex<Option<(PathBuf, Vec<f32>)>>,
    pub export_result: Mutex<Option<Result<PathBuf, String>>>,
}

fn ffmpeg_cmd() -> Result<Command, String> {
    let bin = find_ffmpeg().ok_or_else(|| "FFmpeg wurde nicht gefunden.".to_string())?;
    let mut cmd = Command::new(bin);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    Ok(cmd)
}

/// Liest Videolänge, Auflösung und Audio-Status rein über `ffmpeg -i <file>` aus (ohne ffprobe).
pub fn probe_video_info(path: &Path) -> Result<VideoMeta, String> {
    let mut cmd = ffmpeg_cmd()?;
    cmd.args(["-hide_banner", "-i"])
        .arg(path)
        .stdout(Stdio::null())
        .stderr(Stdio::piped());

    let out = cmd
        .output()
        .map_err(|e| format!("Video-Analyse fehlgeschlagen: {e}"))?;
    let stderr = String::from_utf8_lossy(&out.stderr);

    let mut duration_sec = 0.0_f64;
    let mut width = 1920u32;
    let mut height = 1080u32;
    let mut has_audio = false;

    for line in stderr.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("Duration:") {
            if let Some(dur_str) = rest.split(',').next() {
                if let Some(secs) = parse_hms(dur_str.trim()) {
                    duration_sec = secs;
                }
            }
        }
        if trimmed.contains("Stream #") && trimmed.contains("Video:") {
            // Suche nach Muster "1920x1080"
            for token in trimmed.split([',', ' ']) {
                if let Some((w_s, h_s)) = token.split_once('x') {
                    if let (Ok(w), Ok(h)) = (w_s.parse::<u32>(), h_s.parse::<u32>()) {
                        if w >= 64 && h >= 64 && w <= 16384 && h <= 16384 {
                            width = w;
                            height = h;
                            break;
                        }
                    }
                }
            }
        }
        if trimmed.contains("Stream #") && trimmed.contains("Audio:") {
            has_audio = true;
        }
    }

    if duration_sec <= 0.05 {
        duration_sec = 10.0;
    }

    Ok(VideoMeta {
        duration_sec,
        width,
        height,
        has_audio,
    })
}

fn parse_hms(s: &str) -> Option<f64> {
    let parts: Vec<&str> = s.split(':').collect();
    if parts.len() != 3 {
        return None;
    }
    let h: f64 = parts[0].parse().ok()?;
    let m: f64 = parts[1].parse().ok()?;
    let sec: f64 = parts[2].parse().ok()?;
    Some(h * 3600.0 + m * 60.0 + sec)
}

/// Extrahiert ein einzelnes 480×270 RGBA-Vorschaubild an Zeitstempel `sec`.
pub fn extract_preview_frame(path: &Path, sec: f64) -> Option<Vec<u8>> {
    let mut cmd = ffmpeg_cmd().ok()?;
    let vf = format!(
        "scale={PREVIEW_W}:{PREVIEW_H}:force_original_aspect_ratio=decrease,pad={PREVIEW_W}:{PREVIEW_H}:(ow-iw)/2:(oh-ih)/2:color=0x11141A"
    );
    cmd.args([
        "-hide_banner",
        "-loglevel",
        "error",
        "-ss",
        &format!("{:.3}", sec.max(0.0)),
        "-i",
    ])
    .arg(path)
    .args([
        "-frames:v",
        "1",
        "-vf",
        &vf,
        "-f",
        "rawvideo",
        "-pix_fmt",
        "rgba",
        "pipe:1",
    ])
    .stdout(Stdio::piped())
    .stderr(Stdio::null());

    let out = cmd.output().ok()?;
    let expected = PREVIEW_W * PREVIEW_H * 4;
    if out.stdout.len() >= expected {
        Some(out.stdout[..expected].to_vec())
    } else {
        None
    }
}

/// Extrahiert eine Filmstreifen-Reihe von `THUMB_COUNT` kleinen Vorschaubildern (96×54 RGBA).
fn extract_filmstrip(path: &Path, duration_sec: f64) -> Vec<Vec<u8>> {
    let Ok(mut cmd) = ffmpeg_cmd() else {
        return Vec::new();
    };
    let fps = (THUMB_COUNT as f64 / duration_sec.max(0.5)).clamp(0.05, 30.0);
    let vf = format!(
        "fps={fps:.4},scale={THUMB_W}:{THUMB_H}:force_original_aspect_ratio=increase,crop={THUMB_W}:{THUMB_H}"
    );
    cmd.args(["-hide_banner", "-loglevel", "error", "-i"])
        .arg(path)
        .args([
            "-vf",
            &vf,
            "-frames:v",
            &THUMB_COUNT.to_string(),
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgba",
            "pipe:1",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::null());

    let Ok(out) = cmd.output() else {
        return Vec::new();
    };
    let frame_bytes = THUMB_W * THUMB_H * 4;
    let mut frames = Vec::new();
    let mut offset = 0usize;
    while offset + frame_bytes <= out.stdout.len() && frames.len() < THUMB_COUNT {
        frames.push(out.stdout[offset..offset + frame_bytes].to_vec());
        offset += frame_bytes;
    }
    frames
}

/// Extrahiert eine normalisierte Audio-Wellenform (`0.0..=1.0` pro Bin) aus einer Video- oder Audiodatei.
pub fn extract_waveform(path: &Path, bins: usize) -> Vec<f32> {
    let Ok(mut cmd) = ffmpeg_cmd() else {
        return Vec::new();
    };
    cmd.args(["-hide_banner", "-loglevel", "error", "-i"])
        .arg(path)
        .args(["-vn", "-ac", "1", "-ar", "2000", "-f", "s16le", "pipe:1"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null());

    let Ok(out) = cmd.output() else {
        return Vec::new();
    };
    let raw = out.stdout;
    let total_samples = raw.len() / 2;
    if total_samples == 0 || bins == 0 {
        return Vec::new();
    }

    let mut result = vec![0.0_f32; bins];
    let mut max_val = 0.001_f32;
    for (b, slot) in result.iter_mut().enumerate() {
        let s0 = (b * total_samples) / bins;
        let s1 = (((b + 1) * total_samples) / bins).max(s0 + 1).min(total_samples);
        let mut peak = 0.0_f32;
        for idx in s0..s1 {
            let sample = i16::from_le_bytes([raw[idx * 2], raw[idx * 2 + 1]]) as f32 / 32768.0;
            let a = sample.abs();
            if a > peak {
                peak = a;
            }
        }
        *slot = peak;
        if peak > max_val {
            max_val = peak;
        }
    }

    // Sanfte Normalisierung, damit auch leise Sprache klar sichtbar ist
    let scale = (1.0 / max_val).min(4.0);
    for v in &mut result {
        *v = (*v * scale).clamp(0.0, 1.0);
    }
    result
}

/// Lädt Metadaten, Filmstreifen, Audio-Wellenform & erstes Vorschaubild asynchron im Hintergrund.
pub fn spawn_load_video(path: PathBuf, slots: Arc<EditorAsyncSlots>) {
    thread::spawn(move || {
        let res = probe_video_info(&path).map(|meta| {
            let first_frame_rgba = extract_preview_frame(&path, 0.0);
            let thumbs_rgba = extract_filmstrip(&path, meta.duration_sec);
            let waveform = if meta.has_audio {
                extract_waveform(&path, WAVEFORM_BINS)
            } else {
                Vec::new()
            };
            LoadedVideoAssets {
                path: path.clone(),
                meta,
                thumbs_rgba,
                waveform,
                first_frame_rgba,
            }
        });
        if let Ok(mut g) = slots.loaded_video.lock() {
            *g = Some(res);
        }
    });
}

pub fn spawn_preview_frame(path: PathBuf, sec: f64, req_id: u64, slots: Arc<EditorAsyncSlots>) {
    thread::spawn(move || {
        if let Some(rgba) = extract_preview_frame(&path, sec) {
            if let Ok(mut g) = slots.preview_frame.lock() {
                let newer = g.as_ref().map(|(id, _)| req_id >= *id).unwrap_or(true);
                if newer {
                    *g = Some((req_id, rgba));
                }
            }
        }
    });
}

pub fn spawn_extra_waveform(path: PathBuf, slots: Arc<EditorAsyncSlots>) {
    thread::spawn(move || {
        let wf = extract_waveform(&path, WAVEFORM_BINS);
        if let Ok(mut g) = slots.extra_waveform.lock() {
            *g = Some((path, wf));
        }
    });
}

/// Exportiert das geschnittene/zensierte/neu vertonte Video im Hintergrund.
pub fn spawn_export(req: ExportRequest, slots: Arc<EditorAsyncSlots>) {
    thread::spawn(move || {
        let res = run_export(&req);
        if let Ok(mut g) = slots.export_result.lock() {
            *g = Some(res);
        }
    });
}

fn run_export(req: &ExportRequest) -> Result<PathBuf, String> {
    if req.end_sec <= req.start_sec + 0.05 {
        return Err("Endzeit muss größer als Startzeit sein.".into());
    }

    let stem = req
        .input_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("video");
    let parent = req.input_path.parent().unwrap_or_else(|| Path::new("."));

    let needs_video_reencode = !req.censors.is_empty();
    let needs_audio_edit = match req.audio_mode {
        AudioMixMode::KeepOriginal => req.original_volume_pct != 100,
        AudioMixMode::MuteOriginal => true,
        AudioMixMode::MixExtra | AudioMixMode::ReplaceWithExtra => req.extra_audio_path.is_some(),
    };

    let suffix = if needs_video_reencode || needs_audio_edit {
        "edit"
    } else {
        "cut"
    };
    let out_path = unique_output_path(parent, stem, suffix);
    let trim_len = (req.end_sec - req.start_sec).max(0.1);

    // Fall 1: Nur Kürzen -> blitzschneller, verlustfreier Schnitt (-c copy)
    if !needs_video_reencode && !needs_audio_edit {
        let mut cmd = ffmpeg_cmd()?;
        let out = cmd
            .args([
                "-y",
                "-ss",
                &format!("{:.3}", req.start_sec),
                "-t",
                &format!("{trim_len:.3}"),
                "-i",
            ])
            .arg(&req.input_path)
            .args(["-c", "copy", "-movflags", "+faststart"])
            .arg(&out_path)
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .output()
            .map_err(|e| format!("FFmpeg-Schnitt fehlgeschlagen: {e}"))?;

        if out.status.success() {
            return Ok(out_path);
        }
        return Err(tail_stderr(&out.stderr, "Verlustfreier Schnitt fehlgeschlagen."));
    }

    // Fall 2: Mit Zensur-Boxen und/oder Tonspur-Bearbeitung
    let mut cmd = ffmpeg_cmd()?;
    cmd.args([
        "-y",
        "-ss",
        &format!("{:.3}", req.start_sec),
        "-t",
        &format!("{trim_len:.3}"),
        "-i",
    ])
    .arg(&req.input_path);

    let has_extra = matches!(
        req.audio_mode,
        AudioMixMode::MixExtra | AudioMixMode::ReplaceWithExtra
    ) && req.extra_audio_path.is_some();

    if has_extra {
        if let Some(ref extra_p) = req.extra_audio_path {
            cmd.args(["-i"]).arg(extra_p);
        }
    }

    let mut filter_parts: Vec<String> = Vec::new();

    // Video-Zensur-Pipeline
    let video_map = if needs_video_reencode {
        let vw = req.video_w.max(64) as f32;
        let vh = req.video_h.max(64) as f32;
        let mut cur_label = "0:v".to_string();

        for (idx, c) in req.censors.iter().enumerate() {
            let rx = (((c.x.clamp(0.0, 0.96) * vw).round() as u32) & !1)
                .min(req.video_w.saturating_sub(16));
            let ry = (((c.y.clamp(0.0, 0.96) * vh).round() as u32) & !1)
                .min(req.video_h.saturating_sub(16));
            let rw = (((c.w.clamp(0.02, 1.0) * vw).round() as u32) & !1)
                .max(16)
                .min(req.video_w.saturating_sub(rx) & !1)
                .max(8);
            let rh = (((c.h.clamp(0.02, 1.0) * vh).round() as u32) & !1)
                .max(16)
                .min(req.video_h.saturating_sub(ry) & !1)
                .max(8);

            let enable_expr = if c.full_duration {
                String::new()
            } else {
                let rel_s = (c.start_sec - req.start_sec).max(0.0);
                let rel_e = (c.end_sec - req.start_sec).clamp(rel_s + 0.05, trim_len);
                format!(":enable='between(t,{rel_s:.2},{rel_e:.2})'")
            };

            let next_label = format!("v{idx}");
            match c.style {
                CensorStyle::BlackBox => {
                    filter_parts.push(format!(
                        "[{cur_label}]drawbox=x={rx}:y={ry}:w={rw}:h={rh}:color=black@1.0:t=fill{enable_expr}[{next_label}]"
                    ));
                }
                CensorStyle::Blur => {
                    let base = format!("vb{idx}");
                    let patch = format!("vp{idx}");
                    let blurred = format!("vbl{idx}");
                    // boxblur verlangt radius <= chroma_min / 2 (bei yuv420p also <= min(rw, rh) / 4)
                    let max_rad = (rw.min(rh) / 4).max(1);
                    let rad = (rw.min(rh) / 8).clamp(1, 20).min(max_rad);
                    filter_parts.push(format!(
                        "[{cur_label}]split[{base}][{patch}];[{patch}]crop={rw}:{rh}:{rx}:{ry},boxblur={rad}:2[{blurred}];[{base}][{blurred}]overlay={rx}:{ry}{enable_expr}[{next_label}]"
                    ));
                }
                CensorStyle::Pixelate => {
                    let base = format!("vb{idx}");
                    let patch = format!("vp{idx}");
                    let pix = format!("vpx{idx}");
                    let small_w = (rw / 14).max(4);
                    let small_h = (rh / 14).max(4);
                    filter_parts.push(format!(
                        "[{cur_label}]split[{base}][{patch}];[{patch}]crop={rw}:{rh}:{rx}:{ry},scale={small_w}:{small_h}:flags=neighbor,scale={rw}:{rh}:flags=neighbor[{pix}];[{base}][{pix}]overlay={rx}:{ry}{enable_expr}[{next_label}]"
                    ));
                }
            }
            cur_label = next_label;
        }
        format!("[{cur_label}]")
    } else {
        "0:v:0".to_string()
    };

    // Audio-Pipeline
    let audio_map: Option<String> = match req.audio_mode {
        AudioMixMode::MuteOriginal => None,
        AudioMixMode::KeepOriginal => {
            if !req.has_original_audio {
                None
            } else if req.original_volume_pct != 100 {
                let vol = req.original_volume_pct as f32 / 100.0;
                filter_parts.push(format!("[0:a]volume={vol:.2}[aout]"));
                Some("[aout]".to_string())
            } else {
                Some("0:a:0".to_string())
            }
        }
        AudioMixMode::ReplaceWithExtra => {
            if has_extra {
                let vol = req.extra_volume_pct as f32 / 100.0;
                filter_parts.push(format!(
                    "[1:a]atrim=0:{trim_len:.3},asetpts=PTS-STARTPTS,volume={vol:.2}[aout]"
                ));
                Some("[aout]".to_string())
            } else if req.has_original_audio {
                Some("0:a:0".to_string())
            } else {
                None
            }
        }
        AudioMixMode::MixExtra => {
            if has_extra && req.has_original_audio {
                let v0 = req.original_volume_pct as f32 / 100.0;
                let v1 = req.extra_volume_pct as f32 / 100.0;
                filter_parts.push(format!(
                    "[0:a]volume={v0:.2}[a0];[1:a]atrim=0:{trim_len:.3},asetpts=PTS-STARTPTS,volume={v1:.2}[a1];[a0][a1]amix=inputs=2:duration=first:normalize=0[aout]"
                ));
                Some("[aout]".to_string())
            } else if has_extra {
                let v1 = req.extra_volume_pct as f32 / 100.0;
                filter_parts.push(format!(
                    "[1:a]atrim=0:{trim_len:.3},asetpts=PTS-STARTPTS,volume={v1:.2}[aout]"
                ));
                Some("[aout]".to_string())
            } else if req.has_original_audio {
                Some("0:a:0".to_string())
            } else {
                None
            }
        }
    };

    if !filter_parts.is_empty() {
        cmd.args(["-filter_complex", &filter_parts.join(";")]);
    }

    cmd.args(["-map", &video_map]);
    if let Some(ref amap) = audio_map {
        cmd.args(["-map", amap]);
    } else {
        cmd.arg("-an");
    }

    if needs_video_reencode {
        cmd.args([
            "-c:v", "libx264", "-crf", "22", "-preset", "veryfast", "-pix_fmt", "yuv420p",
        ]);
    } else {
        cmd.args(["-c:v", "copy"]);
    }

    if audio_map.is_some() {
        if needs_audio_edit {
            cmd.args(["-c:a", "aac", "-b:a", "192k"]);
        } else {
            cmd.args(["-c:a", "copy"]);
        }
    }

    cmd.args(["-shortest", "-movflags", "+faststart"])
        .arg(&out_path)
        .stdout(Stdio::null())
        .stderr(Stdio::piped());

    let out = cmd
        .output()
        .map_err(|e| format!("Video-Export fehlgeschlagen: {e}"))?;

    if out.status.success() {
        Ok(out_path)
    } else {
        Err(tail_stderr(&out.stderr, "Video-Export fehlgeschlagen."))
    }
}

fn unique_output_path(dir: &Path, stem: &str, suffix: &str) -> PathBuf {
    let first = dir.join(format!("{stem}_{suffix}.mp4"));
    if !first.exists() {
        return first;
    }
    for n in 2..=999 {
        let cand = dir.join(format!("{stem}_{suffix}_{n}.mp4"));
        if !cand.exists() {
            return cand;
        }
    }
    first
}

fn tail_stderr(stderr: &[u8], fallback: &str) -> String {
    let txt = String::from_utf8_lossy(stderr);
    let tail = txt
        .lines()
        .rev()
        .take(4)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect::<Vec<_>>()
        .join(" | ");
    if tail.is_empty() {
        fallback.to_string()
    } else {
        format!("FFmpeg-Fehler: {tail}")
    }
}
