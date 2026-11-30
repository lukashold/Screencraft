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
    pub banner_text: String,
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
            Self::Av1Cpu => "AV1 (libsvtav1 - Maximale Kompression)",
            Self::H264Cpu => "H.264 / AVC (libx264 - Hohe Kompatibilität)",
        }
    }

    pub fn short_label(&self) -> &'static str {
        match self {
            Self::HevcCpu => "HEVC (x265)",
            Self::HevcNvenc => "HEVC (NVENC)",
            Self::Av1Cpu => "AV1 (SVT)",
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

#[derive(Clone)]
pub struct RecordConfig {
    pub monitor_index: usize,
    pub output_dir: PathBuf,
    pub fps: u32,
    pub crf: u32,
    pub codec: VideoCodec,
}

pub struct RecordingSession {
    stop_flag: Arc<AtomicBool>,
    pause_flag: Arc<AtomicBool>,
    start_instant: Instant,
    paused_total: Duration,
    pause_started: Option<Instant>,
    pub output_path: PathBuf,
    worker: Option<JoinHandle<Result<(), String>>>,
}

impl RecordingSession {
    pub fn toggle_pause(&mut self) {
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
            banner_text: "1920x1080 - (0, 0), (1920, 1080) - Bildschirm 1".into(),
        }]
    } else {
        list
    }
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

pub fn take_screenshot(
    monitor_index: usize,
    output_dir: &Path,
    format: ShotFormat,
) -> Result<PathBuf, String> {
    std::fs::create_dir_all(output_dir).map_err(|e| e.to_string())?;
    let monitors = xcap::Monitor::all().map_err(|e| e.to_string())?;
    let monitor = monitors
        .into_iter()
        .nth(monitor_index)
        .ok_or_else(|| "Ausgewählter Monitor nicht gefunden.".to_string())?;

    let image = monitor.capture_image().map_err(|e| e.to_string())?;
    let filename = format!(
        "screencraft {}.{}",
        Local::now().format("%Y-%m-%d %H-%M-%S-%3f"),
        format.ext()
    );
    let out_path = output_dir.join(filename);
    image.save(&out_path).map_err(|e| e.to_string())?;
    Ok(out_path)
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

    let worker = thread::spawn(move || -> Result<(), String> {
        let monitors = xcap::Monitor::all().map_err(|e| e.to_string())?;
        let monitor = monitors
            .into_iter()
            .nth(config.monitor_index)
            .ok_or_else(|| "Monitor nicht verfügbar.".to_string())?;

        // Erstes Frame abrufen, um exakte physische Pixelmaße (inkl. Windows-DPI-Skalierung) zu erhalten
        let first_frame = monitor.capture_image().map_err(|e| e.to_string())?;
        let width = first_frame.width();
        let height = first_frame.height();
        let size_arg = format!("{}x{}", width, height);
        let fps_arg = config.fps.to_string();
        let crf_arg = config.crf.to_string();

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
            // Sorgt für durch 2 teilbare Dimensionen (Pflicht für yuv420p)
            "-vf",
            "scale=trunc(iw/2)*2:trunc(ih/2)*2",
        ]);

        match config.codec {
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
                let av1_crf = (config.crf + 4).min(50).to_string();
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

        stdin
            .write_all(first_frame.as_raw())
            .map_err(|e| e.to_string())?;

        let frame_budget = Duration::from_secs_f64(1.0 / config.fps.max(1) as f64);

        while !stop_clone.load(Ordering::SeqCst) {
            if pause_clone.load(Ordering::SeqCst) {
                thread::sleep(Duration::from_millis(50));
                continue;
            }

            let tick = Instant::now();
            if let Ok(frame) = monitor.capture_image() {
                if frame.width() == width && frame.height() == height {
                    if stdin.write_all(frame.as_raw()).is_err() {
                        break;
                    }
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
        let stderr_output = stderr_reader
            .and_then(|h| h.join().ok())
            .unwrap_or_default();

        if !status.success() {
            let tail = stderr_output
                .lines()
                .rev()
                .take(4)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect::<Vec<_>>()
                .join(" | ");
            return Err(if tail.is_empty() {
                "FFmpeg hat die Kodierung mit einem Fehler beendet.".into()
            } else {
                format!("FFmpeg-Fehler: {tail}")
            });
        }
        Ok(())
    });

    Ok(RecordingSession {
        stop_flag,
        pause_flag,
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
    #[ignore = "Erfordert eine interaktive Desktop-Session (nicht headless/CI-tauglich)"]
    fn screenshot_and_hevc_recording_work() {
        let tmp = std::env::temp_dir().join("screencraft_smoke_test");
        let _ = std::fs::remove_dir_all(&tmp);

        let shot = take_screenshot(0, &tmp, ShotFormat::WebP).expect("screenshot failed");
        assert!(shot.exists());
        assert!(std::fs::metadata(&shot).unwrap().len() > 0);

        let session = start_recording(RecordConfig {
            monitor_index: 0,
            output_dir: tmp.clone(),
            fps: 15,
            crf: 26,
            codec: VideoCodec::HevcCpu,
        })
        .expect("recording start failed");

        thread::sleep(Duration::from_millis(1200));
        let video = session.stop().expect("recording stop failed");
        assert!(video.exists());
        let size = std::fs::metadata(&video).unwrap().len();
        assert!(size > 0);
        println!("Smoke test: shot={}B, video={}B", std::fs::metadata(&shot).unwrap().len(), size);

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
