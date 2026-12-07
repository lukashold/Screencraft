use crate::recorder::find_ffmpeg;
use std::io::Read;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};

pub const PREVIEW_W: usize = 320;
pub const PREVIEW_H: usize = 180;
const FRAME_BYTES: usize = PREVIEW_W * PREVIEW_H * 4;

#[derive(Default)]
struct SharedPreview {
    rgba: Option<Vec<u8>>,
    seq: u64,
    error: Option<String>,
}

/// Streamt Live-Frames (320×180 RGBA @ 15 FPS) der ausgewählten Webcam über das gebündelte FFmpeg.
/// Nutzt dieselbe DirectShow-Pipeline wie die Aufnahme und gibt die Kamera beim Stoppen sofort frei.
pub struct WebcamPreview {
    active_device: Option<String>,
    stop_flag: Arc<AtomicBool>,
    child: Arc<Mutex<Option<Child>>>,
    shared: Arc<Mutex<SharedPreview>>,
    worker: Option<JoinHandle<()>>,
}

impl WebcamPreview {
    pub fn new() -> Self {
        Self {
            active_device: None,
            stop_flag: Arc::new(AtomicBool::new(false)),
            child: Arc::new(Mutex::new(None)),
            shared: Arc::new(Mutex::new(SharedPreview::default())),
            worker: None,
        }
    }

    pub fn is_active(&self) -> bool {
        self.active_device.is_some()
    }

    /// Startet oder wechselt die Live-Vorschau für das angegebene Gerät (`None` stoppt sofort).
    pub fn ensure_device(&mut self, device: Option<&str>) {
        if self.active_device.as_deref() == device {
            return;
        }
        self.stop();

        let Some(dev_name) = device else {
            return;
        };

        let Some(ffmpeg_bin) = find_ffmpeg() else {
            if let Ok(mut s) = self.shared.lock() {
                s.error = Some("FFmpeg nicht gefunden – Live-Vorschau nicht verfügbar.".into());
            }
            return;
        };

        self.active_device = Some(dev_name.to_string());
        self.stop_flag.store(false, Ordering::SeqCst);
        if let Ok(mut s) = self.shared.lock() {
            s.rgba = None;
            s.error = None;
        }

        let dev_owned = dev_name.to_string();
        let stop_flag = Arc::clone(&self.stop_flag);
        let child_slot = Arc::clone(&self.child);
        let shared = Arc::clone(&self.shared);

        let handle = thread::spawn(move || {
            #[cfg(target_os = "windows")]
            let mut cmd = {
                use std::os::windows::process::CommandExt;
                const CREATE_NO_WINDOW: u32 = 0x08000000;
                let mut c = Command::new(&ffmpeg_bin);
                c.creation_flags(CREATE_NO_WINDOW);
                c.args([
                    "-hide_banner",
                    "-loglevel",
                    "error",
                    "-f",
                    "dshow",
                    "-rtbufsize",
                    "32M",
                    "-i",
                    &format!("video={dev_owned}"),
                ]);
                c
            };

            #[cfg(not(target_os = "windows"))]
            let mut cmd = {
                let mut c = Command::new(&ffmpeg_bin);
                #[cfg(target_os = "macos")]
                c.args([
                    "-hide_banner",
                    "-loglevel",
                    "error",
                    "-f",
                    "avfoundation",
                    "-framerate",
                    "15",
                    "-i",
                    &format!("{dev_owned}:none"),
                ]);
                #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
                c.args([
                    "-hide_banner",
                    "-loglevel",
                    "error",
                    "-f",
                    "v4l2",
                    "-i",
                    &dev_owned,
                ]);
                c
            };

            let vf = format!(
                "scale={PREVIEW_W}:{PREVIEW_H}:force_original_aspect_ratio=decrease,pad={PREVIEW_W}:{PREVIEW_H}:(ow-iw)/2:(oh-ih)/2:color=0x1A1E24"
            );
            cmd.args([
                "-vf",
                &vf,
                "-r",
                "15",
                "-f",
                "rawvideo",
                "-pix_fmt",
                "rgba",
                "pipe:1",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

            let mut spawned = match cmd.spawn() {
                Ok(c) => c,
                Err(e) => {
                    if let Ok(mut s) = shared.lock() {
                        s.error = Some(format!("Webcam-Vorschau konnte nicht gestartet werden: {e}"));
                    }
                    return;
                }
            };

            let Some(mut stdout) = spawned.stdout.take() else {
                let _ = spawned.kill();
                let _ = spawned.wait();
                return;
            };
            let stderr_handle = spawned.stderr.take().map(|mut err_pipe| {
                thread::spawn(move || {
                    let mut buf = String::new();
                    let _ = err_pipe.read_to_string(&mut buf);
                    buf
                })
            });

            if let Ok(mut slot) = child_slot.lock() {
                *slot = Some(spawned);
            }

            let mut frame_buf = vec![0u8; FRAME_BYTES];
            while !stop_flag.load(Ordering::SeqCst) {
                match stdout.read_exact(&mut frame_buf) {
                    Ok(()) => {
                        if let Ok(mut s) = shared.lock() {
                            s.rgba = Some(frame_buf.clone());
                            s.seq = s.seq.wrapping_add(1);
                            s.error = None;
                        }
                    }
                    Err(_) => break,
                }
            }

            // Aufräumen, falls der Prozess noch läuft
            if let Ok(mut slot) = child_slot.lock() {
                if let Some(mut c) = slot.take() {
                    let _ = c.kill();
                    let _ = c.wait();
                }
            }

            if !stop_flag.load(Ordering::SeqCst) {
                let err_txt = stderr_handle
                    .and_then(|h| h.join().ok())
                    .unwrap_or_default();
                let last_line = err_txt
                    .lines()
                    .rev()
                    .find(|l| !l.trim().is_empty())
                    .unwrap_or("Kamera konnte nicht geöffnet werden (evtl. durch andere App belegt oder Datenschutz blockiert).");
                if let Ok(mut s) = shared.lock() {
                    if s.rgba.is_none() {
                        s.error = Some(last_line.trim().to_string());
                    }
                }
            }
        });

        self.worker = Some(handle);
    }

    /// Stoppt den Vorschau-Stream und gibt die Webcam sofort für andere Apps / Aufnahme frei.
    pub fn stop(&mut self) {
        let was_active = self.active_device.take().is_some();
        self.stop_flag.store(true, Ordering::SeqCst);

        if let Ok(mut slot) = self.child.lock() {
            if let Some(mut c) = slot.take() {
                let _ = c.kill();
                let _ = c.wait();
            }
        }
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
        if was_active {
            if let Ok(mut s) = self.shared.lock() {
                s.rgba = None;
                s.error = None;
            }
        }
    }

    /// Liefert `(seq, rgba_bytes)` falls seit `last_seq` ein neues Live-Bild angekommen ist.
    pub fn take_if_newer(&self, last_seq: u64) -> Option<(u64, Vec<u8>)> {
        let s = self.shared.lock().ok()?;
        if s.seq != last_seq {
            s.rgba.as_ref().map(|buf| (s.seq, buf.clone()))
        } else {
            None
        }
    }

    pub fn error(&self) -> Option<String> {
        self.shared.lock().ok().and_then(|s| s.error.clone())
    }
}

impl Drop for WebcamPreview {
    fn drop(&mut self) {
        self.stop();
    }
}
