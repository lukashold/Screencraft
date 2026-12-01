use chrono::Local;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

#[derive(Clone, Debug)]
pub struct MonitorInfo {
    pub index: usize,
    pub width: u32,
    pub height: u32,
    pub x: i32,
    pub y: i32,
    pub banner_text: String,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MonitorTarget {
    Single(usize),
    All,
}

pub fn combined_monitors_bounds(monitors: &[MonitorInfo]) -> (i32, i32, u32, u32) {
    if monitors.is_empty() {
        return (0, 0, 1920, 1080);
    }
    let min_x = monitors.iter().map(|m| m.x).min().unwrap_or(0);
    let min_y = monitors.iter().map(|m| m.y).min().unwrap_or(0);
    let max_x = monitors
        .iter()
        .map(|m| m.x + m.width as i32)
        .max()
        .unwrap_or(1920);
    let max_y = monitors
        .iter()
        .map(|m| m.y + m.height as i32)
        .max()
        .unwrap_or(1080);
    (
        min_x,
        min_y,
        (max_x - min_x).max(1) as u32,
        (max_y - min_y).max(1) as u32,
    )
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum VideoCodec {
    HevcCpu,
    HevcNvenc,
    Av1Cpu,
    H264Cpu,
}

impl VideoCodec {
    pub const ALL: [Self; 4] = [
        Self::HevcCpu,
        Self::HevcNvenc,
        Self::Av1Cpu,
        Self::H264Cpu,
    ];

    pub fn label(&self) -> &'static str {
        match self {
            Self::HevcCpu => "H.265 / HEVC (libx265 - Sehr kleine Datei)",
            Self::HevcNvenc => "H.265 / HEVC (NVIDIA NVENC Hardware)",
            Self::Av1Cpu => "AV1 (libsvtav1 / libaom - Maximale Kompression)",
            Self::H264Cpu => "H.264 / AVC (libx264 - Hohe Kompatibilität)",
        }
    }

    pub fn short_label(&self) -> &'static str {
        match self {
            Self::HevcCpu => "HEVC (x265)",
            Self::HevcNvenc => "HEVC (NVENC)",
            Self::Av1Cpu => "AV1",
            Self::H264Cpu => "H.264 (x264)",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ShotFormat {
    WebP,
    Png,
    Jpg,
}

impl ShotFormat {
    pub const ALL: [Self; 3] = [Self::WebP, Self::Png, Self::Jpg];

    pub fn ext(&self) -> &'static str {
        match self {
            Self::WebP => "webp",
            Self::Png => "png",
            Self::Jpg => "jpg",
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::WebP => "WebP (Klein & verlustarm)",
            Self::Png => "PNG (Verlustfrei)",
            Self::Jpg => "JPG (Kompakt)",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct RegionRect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CaptureMode {
    ScreenFullscreen,
    ScreenRegion(RegionRect),
    Device,
    GamePreset,
}

#[derive(Clone, Debug, Default)]
pub struct DshowDevices {
    pub video_devices: Vec<String>,
    pub audio_devices: Vec<String>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum WebcamCorner {
    BottomRight,
    BottomLeft,
    TopRight,
    TopLeft,
}

impl WebcamCorner {
    pub const ALL: [Self; 4] = [
        Self::BottomRight,
        Self::BottomLeft,
        Self::TopRight,
        Self::TopLeft,
    ];

    pub fn label(&self) -> &'static str {
        match self {
            Self::BottomRight => "Unten rechts",
            Self::BottomLeft => "Unten links",
            Self::TopRight => "Oben rechts",
            Self::TopLeft => "Oben links",
        }
    }

    fn overlay_expr(&self) -> &'static str {
        match self {
            Self::BottomRight => "W-w-20:H-h-20",
            Self::BottomLeft => "20:H-h-20",
            Self::TopRight => "W-w-20:20",
            Self::TopLeft => "20:20",
        }
    }
}

#[derive(Clone, Debug)]
pub struct WebcamOverlayConfig {
    pub device_name: String,
    pub position: WebcamCorner,
    pub width_percent: u32,
}

#[derive(Clone)]
pub struct RecordConfig {
    pub monitor_target: MonitorTarget,
    pub output_dir: PathBuf,
    pub fps: u32,
    pub crf: u32,
    pub codec: VideoCodec,
    pub capture_mode: CaptureMode,
    pub audio_device: Option<String>,
    pub audio_volume_pct: u32,
    pub video_device: Option<String>,
    pub webcam_pip: Option<WebcamOverlayConfig>,
    pub overlay_text: Option<String>,
}

pub struct RecordingSession {
    stop_flag: Arc<AtomicBool>,
    pause_flag: Arc<AtomicBool>,
    pub supports_pause: bool,
    start_instant: Instant,
    paused_total: Duration,
    pause_started: Option<Instant>,
    pub output_path: PathBuf,
    worker: Option<JoinHandle<Result<(), String>>>,
}

impl RecordingSession {
    pub fn toggle_pause(&mut self) {
        if !self.supports_pause {
            return;
        }
        if let Some(p_start) = self.pause_started.take() {
            self.paused_total += p_start.elapsed();
            self.pause_flag.store(false, Ordering::SeqCst);
        } else {
            self.pause_started = Some(Instant::now());
            self.pause_flag.store(true, Ordering::SeqCst);
        }
    }

    pub fn is_paused(&self) -> bool {
        self.pause_flag.load(Ordering::SeqCst)
    }

    pub fn elapsed(&self) -> Duration {
        let current_pause = self
            .pause_started
            .map(|p| p.elapsed())
            .unwrap_or(Duration::ZERO);
        self.start_instant
            .elapsed()
            .saturating_sub(self.paused_total + current_pause)
    }

    pub fn stop(mut self) -> Result<PathBuf, String> {
        self.stop_flag.store(true, Ordering::SeqCst);
        if let Some(handle) = self.worker.take() {
            match handle.join() {
                Ok(res) => res?,
                Err(_) => return Err("Aufnahme-Thread unerwartet beendet.".into()),
            }
        }
        Ok(self.output_path)
    }
}

pub fn detect_monitors() -> Vec<MonitorInfo> {
    let Ok(monitors) = xcap::Monitor::all() else {
        return vec![MonitorInfo {
            index: 0,
            width: 1920,
            height: 1080,
            x: 0,
            y: 0,
            banner_text: "1920x1080 - (0, 0), (1920, 1080) - Bildschirm 1".into(),
        }];
    };

    let list: Vec<MonitorInfo> = monitors
        .into_iter()
        .enumerate()
        .map(|(idx, m)| {
            let w = m.width().unwrap_or(1920);
            let h = m.height().unwrap_or(1080);
            let x = m.x().unwrap_or(0);
            let y = m.y().unwrap_or(0);
            MonitorInfo {
                index: idx,
                width: w,
                height: h,
                x,
                y,
                banner_text: format!(
                    "{}x{} - ({}, {}), ({}, {}) - Bildschirm {}",
                    w,
                    h,
                    x,
                    y,
                    x + w as i32,
                    y + h as i32,
                    idx + 1
                ),
            }
        })
        .collect();

    if list.is_empty() {
        vec![MonitorInfo {
            index: 0,
            width: 1920,
            height: 1080,
            x: 0,
            y: 0,
            banner_text: "1920x1080 - (0, 0), (1920, 1080) - Bildschirm 1".into(),
        }]
    } else {
        list
    }
}

pub fn detect_dshow_devices() -> DshowDevices {
    #[allow(unused_mut)]
    let mut devices = DshowDevices::default();
    #[cfg(target_os = "windows")]
    {
        let mut cmd = Command::new("ffmpeg");
        cmd.args(["-hide_banner", "-list_devices", "true", "-f", "dshow", "-i", "dummy"])
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        hide_console_window(&mut cmd);

        if let Ok(out) = cmd.output() {
            let stderr = String::from_utf8_lossy(&out.stderr);
            for line in stderr.lines() {
                if line.contains("Alternative name") {
                    continue;
                }
                if let Some(first_q) = line.find('"') {
                    if let Some(rel_end) = line[first_q + 1..].find('"') {
                        let name = line[first_q + 1..first_q + 1 + rel_end].to_string();
                        if line.contains("(video)") {
                            devices.video_devices.push(name);
                        } else if line.contains("(audio)") {
                            devices.audio_devices.push(name);
                        }
                    }
                }
            }
        }
    }
    devices
}

pub fn ffmpeg_available() -> bool {
    let mut cmd = Command::new("ffmpeg");
    cmd.arg("-version")
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    hide_console_window(&mut cmd);
    cmd.status().map(|s| s.success()).unwrap_or(false)
}

fn ffmpeg_has_encoder(encoder: &str) -> bool {
    let mut cmd = Command::new("ffmpeg");
    cmd.args(["-hide_banner", "-encoders"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    hide_console_window(&mut cmd);
    let Ok(output) = cmd.output() else {
        return false;
    };
    String::from_utf8_lossy(&output.stdout).contains(encoder)
}

fn hide_console_window(cmd: &mut Command) {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = cmd;
    }
}

#[allow(dead_code)]
pub fn take_screenshot(
    monitor_index: usize,
    output_dir: &Path,
    format: ShotFormat,
) -> Result<PathBuf, String> {
    take_screenshot_area(MonitorTarget::Single(monitor_index), output_dir, format, None)
}

fn capture_monitors_composite(monitors: &[xcap::Monitor]) -> Result<xcap::image::RgbaImage, String> {
    if monitors.is_empty() {
        return Err("Keine Monitore gefunden.".into());
    }
    if monitors.len() == 1 {
        return monitors[0].capture_image().map_err(|e| e.to_string());
    }
    let mut shots = Vec::with_capacity(monitors.len());
    let mut min_x = i32::MAX;
    let mut min_y = i32::MAX;
    let mut max_x = i32::MIN;
    let mut max_y = i32::MIN;

    for m in monitors {
        let img = m.capture_image().map_err(|e| e.to_string())?;
        let mx = m.x().unwrap_or(0);
        let my = m.y().unwrap_or(0);
        let mw = img.width() as i32;
        let mh = img.height() as i32;
        min_x = min_x.min(mx);
        min_y = min_y.min(my);
        max_x = max_x.max(mx + mw);
        max_y = max_y.max(my + mh);
        shots.push((mx, my, img));
    }

    let total_w = (max_x - min_x).max(1) as u32;
    let total_h = (max_y - min_y).max(1) as u32;
    let mut canvas = xcap::image::RgbaImage::new(total_w, total_h);
    for (mx, my, img) in shots {
        let ox = (mx - min_x).max(0) as i64;
        let oy = (my - min_y).max(0) as i64;
        xcap::image::imageops::replace(&mut canvas, &img, ox, oy);
    }
    Ok(canvas)
}

/// Nimmt ein Roh-RGBA-Standbild des gewählten Monitors (oder aller Monitore) auf.
pub fn capture_target_rgba(target: MonitorTarget) -> Result<(u32, u32, Vec<u8>), String> {
    let monitors = xcap::Monitor::all().map_err(|e| e.to_string())?;
    let image = match target {
        MonitorTarget::Single(idx) => monitors
            .into_iter()
            .nth(idx)
            .ok_or_else(|| "Ausgewählter Monitor nicht gefunden.".to_string())?
            .capture_image()
            .map_err(|e| e.to_string())?,
        MonitorTarget::All => capture_monitors_composite(&monitors)?,
    };
    let w = image.width();
    let h = image.height();
    Ok((w, h, image.into_raw()))
}

pub fn take_screenshot_area(
    target: MonitorTarget,
    output_dir: &Path,
    format: ShotFormat,
    region: Option<RegionRect>,
) -> Result<PathBuf, String> {
    std::fs::create_dir_all(output_dir).map_err(|e| e.to_string())?;
    let monitors = xcap::Monitor::all().map_err(|e| e.to_string())?;
    let image = match target {
        MonitorTarget::Single(idx) => monitors
            .into_iter()
            .nth(idx)
            .ok_or_else(|| "Ausgewählter Monitor nicht gefunden.".to_string())?
            .capture_image()
            .map_err(|e| e.to_string())?,
        MonitorTarget::All => capture_monitors_composite(&monitors)?,
    };
    let filename = format!(
        "screencraft {}.{}",
        Local::now().format("%Y-%m-%d %H-%M-%S-%3f"),
        format.ext()
    );
    let out_path = output_dir.join(filename);

    if let Some(reg) = region {
        let img_w = image.width();
        let img_h = image.height();
        let x = reg.x.min(img_w.saturating_sub(2));
        let y = reg.y.min(img_h.saturating_sub(2));
        let w = reg.width.max(2).min(img_w.saturating_sub(x));
        let h = reg.height.max(2).min(img_h.saturating_sub(y));
        let cropped = xcap::image::imageops::crop_imm(&image, x, y, w, h).to_image();
        cropped.save(&out_path).map_err(|e| e.to_string())?;
    } else {
        image.save(&out_path).map_err(|e| e.to_string())?;
    }
    Ok(out_path)
}

fn push_codec_args(cmd: &mut Command, codec: VideoCodec, crf: u32) {
    let crf_arg = crf.to_string();
    match codec {
        VideoCodec::HevcCpu => {
            cmd.args([
                "-c:v", "libx265", "-crf", &crf_arg, "-preset", "veryfast", "-pix_fmt",
                "yuv420p", "-tag:v", "hvc1",
            ]);
        }
        VideoCodec::HevcNvenc => {
            cmd.args([
                "-c:v",
                "hevc_nvenc",
                "-rc",
                "vbr",
                "-cq",
                &crf_arg,
                "-preset",
                "p4",
                "-pix_fmt",
                "yuv420p",
                "-tag:v",
                "hvc1",
            ]);
        }
        VideoCodec::Av1Cpu => {
            let av1_crf = (crf + 4).min(50).to_string();
            if ffmpeg_has_encoder("libsvtav1") {
                cmd.args([
                    "-c:v",
                    "libsvtav1",
                    "-crf",
                    &av1_crf,
                    "-preset",
                    "8",
                    "-pix_fmt",
                    "yuv420p",
                ]);
            } else {
                cmd.args([
                    "-c:v",
                    "libaom-av1",
                    "-crf",
                    &av1_crf,
                    "-cpu-used",
                    "8",
                    "-row-mt",
                    "1",
                    "-pix_fmt",
                    "yuv420p",
                ]);
            }
        }
        VideoCodec::H264Cpu => {
            cmd.args([
                "-c:v", "libx264", "-crf", &crf_arg, "-preset", "veryfast", "-pix_fmt",
                "yuv420p",
            ]);
        }
    }
}

fn build_video_filter(
    frame_w: u32,
    frame_h: u32,
    region: Option<RegionRect>,
    overlay_text: Option<&str>,
) -> String {
    let mut filters = Vec::new();
    if let Some(reg) = region {
        let x = reg.x.min(frame_w.saturating_sub(2));
        let y = reg.y.min(frame_h.saturating_sub(2));
        let w = reg.width.max(2).min(frame_w.saturating_sub(x));
        let h = reg.height.max(2).min(frame_h.saturating_sub(y));
        filters.push(format!("crop={w}:{h}:{x}:{y}"));
    }
    filters.push("scale=trunc(iw/2)*2:trunc(ih/2)*2".to_string());

    if let Some(raw) = overlay_text {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            let escaped = trimmed
                .replace('\\', "\\\\")
                .replace(':', "\\:")
                .replace('\'', "\\'");
            filters.push(format!(
                "drawtext=text='{escaped}':fontcolor=white:fontsize=24:box=1:boxcolor=black@0.5:boxborderw=6:x=20:y=h-th-20"
            ));
        }
    }
    filters.join(",")
}

fn collect_ffmpeg_error(
    status: std::process::ExitStatus,
    stderr_reader: Option<JoinHandle<String>>,
) -> Result<(), String> {
    let stderr_output = stderr_reader
        .and_then(|h| h.join().ok())
        .unwrap_or_default();
    if status.success() {
        return Ok(());
    }
    let tail = stderr_output
        .lines()
        .rev()
        .take(4)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect::<Vec<_>>()
        .join(" | ");
    Err(if tail.is_empty() {
        "FFmpeg hat die Kodierung mit einem Fehler beendet.".into()
    } else {
        format!("FFmpeg-Fehler: {tail}")
    })
}

pub fn start_recording(config: RecordConfig) -> Result<RecordingSession, String> {
    if !ffmpeg_available() {
        return Err(
            "FFmpeg wurde nicht gefunden! Bitte installiere es per: winget install Gyan.FFmpeg"
                .into(),
        );
    }

    std::fs::create_dir_all(&config.output_dir).map_err(|e| e.to_string())?;
    let filename = format!(
        "screencraft {}.mp4",
        Local::now().format("%Y-%m-%d %H-%M-%S-%3f")
    );
    let output_path = config.output_dir.join(filename);
    let thread_out_path = output_path.clone();

    let stop_flag = Arc::new(AtomicBool::new(false));
    let pause_flag = Arc::new(AtomicBool::new(false));
    let stop_clone = Arc::clone(&stop_flag);
    let pause_clone = Arc::clone(&pause_flag);

    if config.capture_mode == CaptureMode::Device {
        let video_dev = config
            .video_device
            .clone()
            .ok_or_else(|| "Kein HDMI-/Webcam-Gerät ausgewählt.".to_string())?;

        let worker = thread::spawn(move || -> Result<(), String> {
            let mut cmd = Command::new("ffmpeg");
            hide_console_window(&mut cmd);

            let input_spec = if let Some(ref audio_dev) = config.audio_device {
                format!("video={video_dev}:audio={audio_dev}")
            } else {
                format!("video={video_dev}")
            };

            let fps_arg = config.fps.to_string();
            let vf = build_video_filter(1920, 1080, None, config.overlay_text.as_deref());

            cmd.args(["-y", "-f", "dshow", "-framerate", &fps_arg, "-i", &input_spec])
                .args(["-vf", &vf]);
            push_codec_args(&mut cmd, config.codec, config.crf);
            if config.audio_device.is_some() {
                cmd.args(["-c:a", "aac", "-b:a", "128k"]);
            }
            cmd.args(["-movflags", "+faststart"])
                .arg(&thread_out_path)
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::piped());

            let mut child = cmd
                .spawn()
                .map_err(|e| format!("FFmpeg-Geräteaufnahme fehlgeschlagen: {e}"))?;
            let stderr_reader = child.stderr.take().map(|mut err_pipe| {
                thread::spawn(move || {
                    let mut buf = String::new();
                    let _ = err_pipe.read_to_string(&mut buf);
                    buf
                })
            });
            let mut stdin = child.stdin.take();

            while !stop_clone.load(Ordering::SeqCst) {
                thread::sleep(Duration::from_millis(50));
            }
            if let Some(ref mut s) = stdin {
                let _ = s.write_all(b"q\n");
                let _ = s.flush();
            }
            drop(stdin);
            let status = child.wait().map_err(|e| e.to_string())?;
            collect_ffmpeg_error(status, stderr_reader)
        });

        return Ok(RecordingSession {
            stop_flag,
            pause_flag,
            supports_pause: false,
            start_instant: Instant::now(),
            paused_total: Duration::ZERO,
            pause_started: None,
            output_path,
            worker: Some(worker),
        });
    }

    let has_audio = config.audio_device.is_some();
    let region = match config.capture_mode {
        CaptureMode::ScreenRegion(r) => Some(r),
        _ => None,
    };

    let worker = thread::spawn(move || -> Result<(), String> {
        let monitors = xcap::Monitor::all().map_err(|e| e.to_string())?;
        let capture_one = || -> Result<xcap::image::RgbaImage, String> {
            match config.monitor_target {
                MonitorTarget::Single(idx) => monitors
                    .get(idx)
                    .ok_or_else(|| "Monitor nicht verfügbar.".to_string())?
                    .capture_image()
                    .map_err(|e| e.to_string()),
                MonitorTarget::All => capture_monitors_composite(&monitors),
            }
        };

        // Erstes Frame abrufen, um exakte physische Pixelmaße (inkl. Windows-DPI-Skalierung) zu erhalten
        let first_frame = capture_one()?;
        let width = first_frame.width();
        let height = first_frame.height();
        let size_arg = format!("{}x{}", width, height);
        let fps_arg = config.fps.to_string();

        let mut cmd = Command::new("ffmpeg");
        hide_console_window(&mut cmd);

        cmd.args([
            "-y",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgba",
            "-video_size",
            &size_arg,
            "-framerate",
            &fps_arg,
            "-i",
            "pipe:0",
        ]);

        let mut next_input_idx = 1usize;
        let webcam_idx = if let Some(ref cam) = config.webcam_pip {
            cmd.args([
                "-f",
                "dshow",
                "-rtbufsize",
                "64M",
                "-i",
                &format!("video={}", cam.device_name),
            ]);
            let idx = next_input_idx;
            next_input_idx += 1;
            Some(idx)
        } else {
            None
        };

        let audio_idx = if let Some(ref audio_dev) = config.audio_device {
            cmd.args(["-f", "dshow", "-i", &format!("audio={audio_dev}")]);
            let idx = next_input_idx;
            Some(idx)
        } else {
            None
        };

        if let (Some(ref cam), Some(cam_in)) = (&config.webcam_pip, webcam_idx) {
            let base_w = region.map(|r| r.width).unwrap_or(width);
            let cam_w = ((base_w * cam.width_percent.clamp(10, 45) / 100) / 2 * 2).max(160);
            let bg_filter = build_video_filter(width, height, region, None);
            let ox_oy = cam.position.overlay_expr();

            let complex = if let Some(text) = config.overlay_text.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                let escaped = text
                    .replace('\\', "\\\\")
                    .replace(':', "\\:")
                    .replace('\'', "\\'");
                format!(
                    "[0:v]{bg_filter}[bg];[{cam_in}:v]scale={cam_w}:-2[cam];[bg][cam]overlay={ox_oy}:shortest=1[ov];[ov]drawtext=text='{escaped}':fontcolor=white:fontsize=24:box=1:boxcolor=black@0.5:boxborderw=6:x=20:y=h-th-20[outv]"
                )
            } else {
                format!(
                    "[0:v]{bg_filter}[bg];[{cam_in}:v]scale={cam_w}:-2[cam];[bg][cam]overlay={ox_oy}:shortest=1[outv]"
                )
            };

            cmd.args(["-filter_complex", &complex, "-map", "[outv]"]);
            if let Some(a_in) = audio_idx {
                cmd.args(["-map", &format!("{a_in}:a")]);
            }
        } else {
            let vf = build_video_filter(width, height, region, config.overlay_text.as_deref());
            cmd.args(["-vf", &vf]);
        }

        push_codec_args(&mut cmd, config.codec, config.crf);
        if config.audio_device.is_some() {
            if config.audio_volume_pct != 100 {
                let vol = format!("volume={:.2}", config.audio_volume_pct as f32 / 100.0);
                cmd.args(["-af", &vol]);
            }
            cmd.args(["-c:a", "aac", "-b:a", "128k", "-shortest"]);
        }

        cmd.args(["-movflags", "+faststart"])
            .arg(&thread_out_path)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());

        let mut child = cmd
            .spawn()
            .map_err(|e| format!("FFmpeg-Start fehlgeschlagen: {e}"))?;

        let stderr_reader = child.stderr.take().map(|mut err_pipe| {
            thread::spawn(move || {
                let mut buf = String::new();
                let _ = err_pipe.read_to_string(&mut buf);
                buf
            })
        });

        let mut stdin = child
            .stdin
            .take()
            .ok_or_else(|| "FFmpeg-Stdin konnte nicht geöffnet werden.".to_string())?;

        let mut last_raw = first_frame.into_raw();
        stdin.write_all(&last_raw).map_err(|e| e.to_string())?;
        let mut frames_written: u64 = 1;

        let fps = config.fps.max(1);
        let frame_budget = Duration::from_secs_f64(1.0 / fps as f64);
        let active_start = Instant::now();

        while !stop_clone.load(Ordering::SeqCst) {
            if !has_audio && pause_clone.load(Ordering::SeqCst) {
                thread::sleep(Duration::from_millis(50));
                continue;
            }

            let tick = Instant::now();
            if let Ok(frame) = capture_one() {
                if frame.width() == width && frame.height() == height {
                    last_raw = frame.into_raw();
                }
            }

            if stdin.write_all(&last_raw).is_err() {
                break;
            }
            frames_written += 1;

            // Bei aktiver Audio-Aufnahme ggf. fehlende Frames auffüllen, damit Bild & Ton synchron bleiben
            if has_audio {
                let target_frames = (active_start.elapsed().as_secs_f64() * fps as f64).floor() as u64;
                while frames_written < target_frames && !stop_clone.load(Ordering::SeqCst) {
                    if stdin.write_all(&last_raw).is_err() {
                        break;
                    }
                    frames_written += 1;
                }
            }

            let elapsed = tick.elapsed();
            if elapsed < frame_budget {
                thread::sleep(frame_budget - elapsed);
            }
        }

        // Schließt die Pipe sauber, damit FFmpeg den MP4-Header finalisiert
        drop(stdin);
        let status = child.wait().map_err(|e| e.to_string())?;
        collect_ffmpeg_error(status, stderr_reader)
    });

    Ok(RecordingSession {
        stop_flag,
        pause_flag,
        supports_pause: !has_audio,
        start_instant: Instant::now(),
        paused_total: Duration::ZERO,
        pause_started: None,
        output_path,
        worker: Some(worker),
    })
}

pub fn start_audio_recording(output_dir: &Path, audio_device: &str) -> Result<RecordingSession, String> {
    if !ffmpeg_available() {
        return Err(
            "FFmpeg wurde nicht gefunden! Bitte installiere es per: winget install Gyan.FFmpeg"
                .into(),
        );
    }
    std::fs::create_dir_all(output_dir).map_err(|e| e.to_string())?;
    let filename = format!(
        "screencraft {}.m4a",
        Local::now().format("%Y-%m-%d %H-%M-%S-%3f")
    );
    let output_path = output_dir.join(filename);
    let thread_out_path = output_path.clone();
    let dev = audio_device.to_string();

    let stop_flag = Arc::new(AtomicBool::new(false));
    let pause_flag = Arc::new(AtomicBool::new(false));
    let stop_clone = Arc::clone(&stop_flag);

    let worker = thread::spawn(move || -> Result<(), String> {
        let mut cmd = Command::new("ffmpeg");
        hide_console_window(&mut cmd);
        cmd.args([
            "-y",
            "-f",
            "dshow",
            "-i",
            &format!("audio={dev}"),
            "-c:a",
            "aac",
            "-b:a",
            "192k",
        ])
        .arg(&thread_out_path)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());

        let mut child = cmd
            .spawn()
            .map_err(|e| format!("Audio-Aufnahme fehlgeschlagen: {e}"))?;
        let stderr_reader = child.stderr.take().map(|mut err_pipe| {
            thread::spawn(move || {
                let mut buf = String::new();
                let _ = err_pipe.read_to_string(&mut buf);
                buf
            })
        });
        let mut stdin = child.stdin.take();

        while !stop_clone.load(Ordering::SeqCst) {
            thread::sleep(Duration::from_millis(50));
        }
        if let Some(ref mut s) = stdin {
            let _ = s.write_all(b"q\n");
            let _ = s.flush();
        }
        drop(stdin);
        let status = child.wait().map_err(|e| e.to_string())?;
        collect_ffmpeg_error(status, stderr_reader)
    });

    Ok(RecordingSession {
        stop_flag,
        pause_flag,
        supports_pause: false,
        start_instant: Instant::now(),
        paused_total: Duration::ZERO,
        pause_started: None,
        output_path,
        worker: Some(worker),
    })
}

pub fn lossless_trim_video(input: &Path, start_sec: f64, end_sec: f64) -> Result<PathBuf, String> {
    if end_sec <= start_sec {
        return Err("Endzeit muss größer als Startzeit sein.".into());
    }
    let stem = input
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("video");
    let parent = input.parent().unwrap_or_else(|| Path::new("."));
    let out_path = parent.join(format!("{stem}_cut.mp4"));

    let mut cmd = Command::new("ffmpeg");
    hide_console_window(&mut cmd);
    let status = cmd
        .args([
            "-y",
            "-ss",
            &format!("{start_sec:.2}"),
            "-to",
            &format!("{end_sec:.2}"),
            "-i",
        ])
        .arg(input)
        .args(["-c", "copy"])
        .arg(&out_path)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|e| e.to_string())?;

    if status.success() {
        Ok(out_path)
    } else {
        Err("Verlustfreier Schnitt fehlgeschlagen.".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn monitors_and_ffmpeg_work() {
        let monitors = detect_monitors();
        assert!(!monitors.is_empty());
        assert!(ffmpeg_available());
    }

    #[test]
    fn lossless_trim_rejects_invalid_range() {
        let err = lossless_trim_video(Path::new("dummy.mp4"), 10.0, 5.0).unwrap_err();
        assert!(err.contains("Endzeit"));
    }

    #[test]
    fn video_filter_builds_crop_and_drawtext() {
        let vf = build_video_filter(
            1920,
            1200,
            Some(RegionRect {
                x: 100,
                y: 50,
                width: 1280,
                height: 720,
            }),
            Some("Test: 'Demo'"),
        );
        assert!(vf.contains("crop=1280:720:100:50"));
        assert!(vf.contains("scale=trunc(iw/2)*2:trunc(ih/2)*2"));
        assert!(vf.contains("drawtext="));
    }

    #[test]
    #[ignore = "Erfordert eine interaktive Desktop-Session (nicht headless/CI-tauglich)"]
    fn screenshot_and_hevc_recording_work() {
        let tmp = std::env::temp_dir().join("screencraft_smoke_test");
        let _ = std::fs::remove_dir_all(&tmp);

        let shot = take_screenshot(0, &tmp, ShotFormat::WebP).expect("screenshot failed");
        assert!(shot.exists());
        assert!(std::fs::metadata(&shot).unwrap().len() > 0);

        let session = start_recording(RecordConfig {
            monitor_target: MonitorTarget::Single(0),
            output_dir: tmp.clone(),
            fps: 15,
            crf: 26,
            codec: VideoCodec::HevcCpu,
            capture_mode: CaptureMode::ScreenFullscreen,
            audio_device: None,
            audio_volume_pct: 100,
            video_device: None,
            webcam_pip: None,
            overlay_text: None,
        })
        .expect("recording start failed");

        thread::sleep(Duration::from_millis(1200));
        let video = session.stop().expect("recording stop failed");
        assert!(video.exists());
        let size = std::fs::metadata(&video).unwrap().len();
        assert!(size > 0);
        println!(
            "Smoke test: shot={}B, video={}B",
            std::fs::metadata(&shot).unwrap().len(),
            size
        );

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
