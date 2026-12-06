use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{SampleFormat, Stream};
use std::collections::VecDeque;
use std::fs::File;
use std::io::{BufWriter, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

const TARGET_SAMPLE_RATE: u32 = 48_000;
const TARGET_CHANNELS: u16 = 2;
/// Maximal ~250 ms Puffer pro Spur, damit auch bei langen Aufnahmen kein Drift entsteht.
const MAX_QUEUE_SAMPLES: usize = (TARGET_SAMPLE_RATE as usize) * (TARGET_CHANNELS as usize) / 4;

/// Hält laufende CPAL-Streams zur Echtzeit-Pegelmessung (Mikrofon & Lautsprecher-Loopback).
pub struct AudioMonitor {
    mic_level: Arc<AtomicU32>,
    speaker_level: Arc<AtomicU32>,
    _mic_stream: Option<Stream>,
    _speaker_stream: Option<Stream>,
    active_mic_name: Option<String>,
    active_speaker_name: Option<String>,
    mic_error: Option<String>,
    paused_for_recording: bool,
}

/// Listet alle Eingabegeräte (Mikrofone) direkt über das native OS-Audio-Backend (WASAPI/CoreAudio/ALSA).
/// Benötigt weder FFmpeg noch DirectShow und funktioniert zuverlässig mit Umlauten & Sonderzeichen.
pub fn list_input_devices() -> Vec<String> {
    let host = cpal::default_host();
    let Ok(devs) = host.input_devices() else {
        return Vec::new();
    };
    let mut names = Vec::new();
    for d in devs {
        if let Ok(name) = d.name() {
            let trimmed = name.trim().to_string();
            if !trimmed.is_empty() && !names.iter().any(|existing: &String| existing == &trimmed) {
                names.push(trimmed);
            }
        }
    }
    names
}

pub fn default_input_device_name() -> Option<String> {
    cpal::default_host()
        .default_input_device()
        .and_then(|d| d.name().ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

pub fn list_output_devices() -> Vec<String> {
    let host = cpal::default_host();
    let Ok(devs) = host.output_devices() else {
        return Vec::new();
    };
    let mut names = Vec::new();
    for d in devs {
        if let Ok(name) = d.name() {
            let trimmed = name.trim().to_string();
            if !trimmed.is_empty() && !names.iter().any(|existing: &String| existing == &trimmed) {
                names.push(trimmed);
            }
        }
    }
    names
}

impl AudioMonitor {
    pub fn new(preferred_mic: Option<&str>) -> Self {
        let mic_level = Arc::new(AtomicU32::new(0));
        let speaker_level = Arc::new(AtomicU32::new(0));

        let (mic_stream, active_mic_name, mic_error) =
            open_mic_monitor_stream(preferred_mic, Arc::clone(&mic_level));
        let (speaker_stream, active_speaker_name) =
            open_speaker_loopback_monitor_stream(None, Arc::clone(&speaker_level));

        Self {
            mic_level,
            speaker_level,
            _mic_stream: mic_stream,
            _speaker_stream: speaker_stream,
            active_mic_name,
            active_speaker_name,
            mic_error,
            paused_for_recording: false,
        }
    }

    pub fn mic_level_arc(&self) -> Arc<AtomicU32> {
        Arc::clone(&self.mic_level)
    }

    pub fn speaker_level_arc(&self) -> Arc<AtomicU32> {
        Arc::clone(&self.speaker_level)
    }

    pub fn mic_ok(&self) -> bool {
        self._mic_stream.is_some() || self.paused_for_recording
    }

    pub fn mic_error(&self) -> Option<&str> {
        self.mic_error.as_deref()
    }

    /// Gibt die Monitoring-Streams während einer Aufnahme frei, damit es bei USB-/Bluetooth-Treibern
    /// keinen Konflikt zwischen Pegelmesser und Aufnahme-Stream gibt.
    pub fn suspend_for_recording(&mut self) {
        self.paused_for_recording = true;
        self._mic_stream = None;
        self._speaker_stream = None;
    }

    pub fn resume_after_recording(
        &mut self,
        preferred_mic: Option<&str>,
        preferred_speaker: Option<&str>,
        speaker_enabled: bool,
    ) {
        self.paused_for_recording = false;
        self._mic_stream = None;
        self._speaker_stream = None;
        self.mic_level.store(0, Ordering::Relaxed);
        self.speaker_level.store(0, Ordering::Relaxed);

        let (mic_stream, mic_name, mic_err) =
            open_mic_monitor_stream(preferred_mic, Arc::clone(&self.mic_level));
        self._mic_stream = mic_stream;
        self.active_mic_name = mic_name;
        self.mic_error = mic_err;

        if speaker_enabled {
            let (sp_stream, sp_name) = open_speaker_loopback_monitor_stream(
                preferred_speaker,
                Arc::clone(&self.speaker_level),
            );
            self._speaker_stream = sp_stream;
            self.active_speaker_name = sp_name;
        } else {
            self.active_speaker_name = None;
        }
    }

    pub fn switch_mic(&mut self, preferred_mic: Option<&str>) {
        if self.paused_for_recording {
            self.active_mic_name = preferred_mic.map(ToString::to_string);
            return;
        }
        if self.active_mic_name.as_deref() == preferred_mic && self._mic_stream.is_some() {
            return;
        }
        self._mic_stream = None;
        self.mic_level.store(0, Ordering::Relaxed);
        let (stream, name, err) =
            open_mic_monitor_stream(preferred_mic, Arc::clone(&self.mic_level));
        self._mic_stream = stream;
        self.active_mic_name = name;
        self.mic_error = err;
    }

    pub fn switch_speaker(&mut self, preferred_speaker: Option<&str>, enabled: bool) {
        if self.paused_for_recording {
            self.active_speaker_name = if enabled {
                preferred_speaker.map(ToString::to_string)
            } else {
                None
            };
            return;
        }
        if !enabled {
            self._speaker_stream = None;
            self.active_speaker_name = None;
            self.speaker_level.store(0, Ordering::Relaxed);
            return;
        }
        if self.active_speaker_name.as_deref() == preferred_speaker
            && self._speaker_stream.is_some()
        {
            return;
        }
        self._speaker_stream = None;
        self.speaker_level.store(0, Ordering::Relaxed);
        let (stream, name) = open_speaker_loopback_monitor_stream(
            preferred_speaker,
            Arc::clone(&self.speaker_level),
        );
        self._speaker_stream = stream;
        self.active_speaker_name = name;
    }

    pub fn mic_level(&self) -> f32 {
        let val = f32::from_bits(self.mic_level.load(Ordering::Relaxed));
        let decayed = (val * 0.88).clamp(0.0, 1.0);
        self.mic_level.store(decayed.to_bits(), Ordering::Relaxed);
        val.clamp(0.0, 1.0)
    }

    pub fn speaker_level(&self) -> f32 {
        let val = f32::from_bits(self.speaker_level.load(Ordering::Relaxed));
        let decayed = (val * 0.88).clamp(0.0, 1.0);
        self.speaker_level
            .store(decayed.to_bits(), Ordering::Relaxed);
        val.clamp(0.0, 1.0)
    }
}

/// Konfiguration für die native CPAL/WASAPI-Audioaufnahme (Mikrofon + optionaler Systemton).
#[derive(Clone, Debug)]
pub struct AudioCaptureConfig {
    /// `None` = Mikrofon aus, `Some(None)` = Standard-Mikrofon, `Some(Some(name))` = bestimmtes Mikrofon
    pub mic: Option<Option<String>>,
    pub mic_volume_pct: u32,
    /// `None` = Lautsprecher/Systemton aus, `Some(None)` = Standard-Ausgabegerät, `Some(Some(name))` = bestimmtes Ausgabegerät
    pub speaker: Option<Option<String>>,
    pub speaker_volume_pct: u32,
    pub mic_level_meter: Option<Arc<AtomicU32>>,
    pub speaker_level_meter: Option<Arc<AtomicU32>>,
}

impl AudioCaptureConfig {
    pub fn is_enabled(&self) -> bool {
        self.mic.is_some() || self.speaker.is_some()
    }
}

/// Laufende native Audio-Aufnahme, die eine 48 kHz Stereo-WAV-Datei in Echtzeit schreibt.
pub struct AudioCaptureSession {
    stop_flag: Arc<AtomicBool>,
    wav_path: PathBuf,
    worker: Option<JoinHandle<Result<(), String>>>,
}

impl AudioCaptureSession {
    pub fn start(
        wav_path: PathBuf,
        cfg: AudioCaptureConfig,
        pause_flag: Arc<AtomicBool>,
    ) -> Result<Self, String> {
        let stop_flag = Arc::new(AtomicBool::new(false));
        let stop_clone = Arc::clone(&stop_flag);
        let path_clone = wav_path.clone();

        // Start-Prüfung auf einem eigenen Thread, aber synchrones Rückmelden ob mind. 1 Stream geöffnet werden konnte
        let (init_tx, init_rx) = std::sync::mpsc::channel::<Result<(), String>>();

        let worker = thread::spawn(move || -> Result<(), String> {
            let mic_queue: Arc<Mutex<VecDeque<f32>>> = Arc::new(Mutex::new(VecDeque::new()));
            let speaker_queue: Arc<Mutex<VecDeque<f32>>> = Arc::new(Mutex::new(VecDeque::new()));

            let mut opened_any = false;
            let mut open_errors = Vec::new();

            let _mic_stream = if let Some(ref mic_pref) = cfg.mic {
                match open_capture_input_stream(
                    mic_pref.as_deref(),
                    Arc::clone(&mic_queue),
                    cfg.mic_level_meter.clone(),
                ) {
                    Ok(s) => {
                        opened_any = true;
                        Some(s)
                    }
                    Err(e) => {
                        open_errors.push(format!("Mikrofon: {e}"));
                        None
                    }
                }
            } else {
                None
            };

            let _speaker_stream = if let Some(ref sp_pref) = cfg.speaker {
                match open_capture_loopback_stream(
                    sp_pref.as_deref(),
                    Arc::clone(&speaker_queue),
                    cfg.speaker_level_meter.clone(),
                ) {
                    Ok(s) => {
                        opened_any = true;
                        Some(s)
                    }
                    Err(e) => {
                        open_errors.push(format!("Lautsprecher: {e}"));
                        None
                    }
                }
            } else {
                None
            };

            if !opened_any {
                let reason = if open_errors.is_empty() {
                    "Kein Audiogerät aktiviert.".to_string()
                } else {
                    format!(
                        "Audio-Zugriff fehlgeschlagen ({}). Prüfe Windows Datenschutz -> Mikrofon.",
                        open_errors.join("; ")
                    )
                };
                let _ = init_tx.send(Err(reason.clone()));
                return Err(reason);
            }

            let file = match File::create(&path_clone) {
                Ok(f) => f,
                Err(e) => {
                    let msg = format!("Temporäre Audiodatei konnte nicht erstellt werden: {e}");
                    let _ = init_tx.send(Err(msg.clone()));
                    return Err(msg);
                }
            };
            let mut writer = BufWriter::new(file);
            if let Err(e) = write_wav_header(&mut writer, 0) {
                let msg = format!("WAV-Header konnte nicht geschrieben werden: {e}");
                let _ = init_tx.send(Err(msg.clone()));
                return Err(msg);
            }

            let _ = init_tx.send(Ok(()));

            let mic_gain = (cfg.mic_volume_pct as f32 / 100.0).clamp(0.0, 2.5);
            let sp_gain = (cfg.speaker_volume_pct as f32 / 100.0).clamp(0.0, 2.5);
            let has_mic = _mic_stream.is_some();
            let has_sp = _speaker_stream.is_some();

            let mut active_elapsed = Duration::ZERO;
            let mut last_tick = Instant::now();
            let mut frames_written: u64 = 0;
            let mut data_bytes: u32 = 0;
            let mut pcm_chunk: Vec<u8> = Vec::with_capacity(4096);

            while !stop_clone.load(Ordering::SeqCst) {
                thread::sleep(Duration::from_millis(20));
                let now = Instant::now();
                let dt = now.saturating_duration_since(last_tick);
                last_tick = now;

                if pause_flag.load(Ordering::SeqCst) {
                    // Während der Pause laufende Audio-Puffer verwerfen, damit nach Fortsetzen kein Versatz entsteht
                    if let Ok(mut q) = mic_queue.lock() {
                        q.clear();
                    }
                    if let Ok(mut q) = speaker_queue.lock() {
                        q.clear();
                    }
                    continue;
                }

                active_elapsed += dt;
                let target_frames =
                    (active_elapsed.as_secs_f64() * TARGET_SAMPLE_RATE as f64).floor() as u64;
                if target_frames <= frames_written {
                    continue;
                }
                let needed_frames = (target_frames - frames_written).min(TARGET_SAMPLE_RATE as u64) as usize;
                let needed_samples = needed_frames * (TARGET_CHANNELS as usize);

                let mic_samples = if has_mic {
                    drain_samples(&mic_queue, needed_samples)
                } else {
                    Vec::new()
                };
                let sp_samples = if has_sp {
                    drain_samples(&speaker_queue, needed_samples)
                } else {
                    Vec::new()
                };

                pcm_chunk.clear();
                pcm_chunk.reserve(needed_samples * 2);
                for i in 0..needed_samples {
                    let m = mic_samples.get(i).copied().unwrap_or(0.0) * mic_gain;
                    let s = sp_samples.get(i).copied().unwrap_or(0.0) * sp_gain;
                    let mixed = soft_clip(m + s);
                    let sample_i16 = (mixed * 32767.0).round().clamp(-32768.0, 32767.0) as i16;
                    pcm_chunk.extend_from_slice(&sample_i16.to_le_bytes());
                }

                if writer.write_all(&pcm_chunk).is_ok() {
                    data_bytes = data_bytes.saturating_add(pcm_chunk.len() as u32);
                    frames_written += needed_frames as u64;
                }
            }

            let _ = writer.flush();
            let mut inner = writer
                .into_inner()
                .map_err(|e| format!("Audio-Puffer konnte nicht geschrieben werden: {e}"))?;
            let _ = inner.seek(SeekFrom::Start(0));
            let _ = write_wav_header(&mut inner, data_bytes);
            let _ = inner.flush();
            Ok(())
        });

        match init_rx.recv_timeout(Duration::from_secs(5)) {
            Ok(Ok(())) => Ok(Self {
                stop_flag,
                wav_path,
                worker: Some(worker),
            }),
            Ok(Err(e)) => {
                let _ = worker.join();
                Err(e)
            }
            Err(_) => {
                stop_flag.store(true, Ordering::SeqCst);
                let _ = worker.join();
                Err("Zeitüberschreitung beim Öffnen des Audiogeräts.".into())
            }
        }
    }

    pub fn stop(mut self) -> Result<PathBuf, String> {
        self.stop_flag.store(true, Ordering::SeqCst);
        if let Some(handle) = self.worker.take() {
            match handle.join() {
                Ok(res) => res?,
                Err(_) => return Err("Audio-Aufnahme-Thread unerwartet beendet.".into()),
            }
        }
        Ok(self.wav_path)
    }
}

fn soft_clip(x: f32) -> f32 {
    if x > 1.0 || x < -1.0 {
        x.tanh()
    } else {
        x
    }
}

fn drain_samples(queue: &Arc<Mutex<VecDeque<f32>>>, count: usize) -> Vec<f32> {
    let Ok(mut q) = queue.lock() else {
        return Vec::new();
    };
    let take = count.min(q.len());
    let mut out = Vec::with_capacity(take);
    for _ in 0..take {
        if let Some(v) = q.pop_front() {
            out.push(v);
        }
    }
    out
}

fn push_resampled_stereo(
    queue: &Arc<Mutex<VecDeque<f32>>>,
    input: &[f32],
    in_channels: usize,
    in_rate: u32,
) {
    if input.is_empty() || in_channels == 0 || in_rate == 0 {
        return;
    }
    let in_frames = input.len() / in_channels;
    if in_frames == 0 {
        return;
    }

    let frame_lr = |idx: usize| -> (f32, f32) {
        let base = idx * in_channels;
        if in_channels == 1 {
            let s = input[base];
            (s, s)
        } else {
            (input[base], input[base + 1])
        }
    };

    let Ok(mut q) = queue.lock() else {
        return;
    };

    if in_rate == TARGET_SAMPLE_RATE {
        for i in 0..in_frames {
            let (l, r) = frame_lr(i);
            q.push_back(l);
            q.push_back(r);
        }
    } else {
        let out_frames = ((in_frames as f64) * (TARGET_SAMPLE_RATE as f64) / (in_rate as f64))
            .round()
            .max(1.0) as usize;
        let ratio = (in_frames as f64) / (out_frames as f64);
        for o in 0..out_frames {
            let src_pos = o as f64 * ratio;
            let idx0 = (src_pos.floor() as usize).min(in_frames - 1);
            let idx1 = (idx0 + 1).min(in_frames - 1);
            let frac = (src_pos - idx0 as f64) as f32;
            let (l0, r0) = frame_lr(idx0);
            let (l1, r1) = frame_lr(idx1);
            q.push_back(l0 + (l1 - l0) * frac);
            q.push_back(r0 + (r1 - r0) * frac);
        }
    }

    while q.len() > MAX_QUEUE_SAMPLES {
        q.pop_front();
        q.pop_front();
    }
}

fn write_wav_header<W: Write>(w: &mut W, data_bytes: u32) -> std::io::Result<()> {
    let byte_rate = TARGET_SAMPLE_RATE * (TARGET_CHANNELS as u32) * 2;
    let block_align = TARGET_CHANNELS * 2;
    let riff_size = 36u32.saturating_add(data_bytes);

    w.write_all(b"RIFF")?;
    w.write_all(&riff_size.to_le_bytes())?;
    w.write_all(b"WAVE")?;
    w.write_all(b"fmt ")?;
    w.write_all(&16u32.to_le_bytes())?; // PCM chunk size
    w.write_all(&1u16.to_le_bytes())?; // PCM format
    w.write_all(&TARGET_CHANNELS.to_le_bytes())?;
    w.write_all(&TARGET_SAMPLE_RATE.to_le_bytes())?;
    w.write_all(&byte_rate.to_le_bytes())?;
    w.write_all(&block_align.to_le_bytes())?;
    w.write_all(&16u16.to_le_bytes())?; // Bits per sample
    w.write_all(b"data")?;
    w.write_all(&data_bytes.to_le_bytes())?;
    Ok(())
}

fn update_peak(target: &AtomicU32, rms: f32) {
    let boosted = (rms * 5.5).sqrt().clamp(0.0, 1.0);
    let prev = f32::from_bits(target.load(Ordering::Relaxed));
    let next = if boosted > prev {
        boosted
    } else {
        prev * 0.72 + boosted * 0.28
    };
    target.store(next.to_bits(), Ordering::Relaxed);
}

fn compute_rms(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let sum_sq: f32 = samples.iter().map(|&s| s * s).sum();
    (sum_sq / samples.len() as f32).sqrt()
}

fn build_pcm_stream(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    format: SampleFormat,
    queue: Option<Arc<Mutex<VecDeque<f32>>>>,
    level: Option<Arc<AtomicU32>>,
) -> Result<Stream, String> {
    let channels = config.channels as usize;
    let sample_rate = config.sample_rate.0;
    let err_fn = |_| {};

    let handle_f32 = move |samples: &[f32]| {
        if let Some(ref lvl) = level {
            update_peak(lvl, compute_rms(samples));
        }
        if let Some(ref q) = queue {
            push_resampled_stereo(q, samples, channels, sample_rate);
        }
    };

    let stream = match format {
        SampleFormat::F32 => {
            let cb = handle_f32;
            device.build_input_stream(config, move |data: &[f32], _| cb(data), err_fn, None)
        }
        SampleFormat::I16 => {
            let cb = handle_f32;
            device.build_input_stream(
                config,
                move |data: &[i16], _| {
                    let converted: Vec<f32> =
                        data.iter().map(|&s| s as f32 / i16::MAX as f32).collect();
                    cb(&converted);
                },
                err_fn,
                None,
            )
        }
        SampleFormat::U16 => {
            let cb = handle_f32;
            device.build_input_stream(
                config,
                move |data: &[u16], _| {
                    let converted: Vec<f32> = data
                        .iter()
                        .map(|&s| (s as f32 - 32768.0) / 32768.0)
                        .collect();
                    cb(&converted);
                },
                err_fn,
                None,
            )
        }
        SampleFormat::I32 => {
            let cb = handle_f32;
            device.build_input_stream(
                config,
                move |data: &[i32], _| {
                    let converted: Vec<f32> =
                        data.iter().map(|&s| s as f32 / i32::MAX as f32).collect();
                    cb(&converted);
                },
                err_fn,
                None,
            )
        }
        SampleFormat::F64 => {
            let cb = handle_f32;
            device.build_input_stream(
                config,
                move |data: &[f64], _| {
                    let converted: Vec<f32> = data.iter().map(|&s| s as f32).collect();
                    cb(&converted);
                },
                err_fn,
                None,
            )
        }
        other => {
            return Err(format!("Nicht unterstütztes Audio-Sampleformat: {other:?}"));
        }
    }
    .map_err(|e| e.to_string())?;

    stream.play().map_err(|e| e.to_string())?;
    Ok(stream)
}

fn find_input_device(preferred: Option<&str>) -> Option<cpal::Device> {
    let host = cpal::default_host();
    if let Some(target_name) = preferred {
        let exact_or_partial = host.input_devices().ok().and_then(|devs| {
            let all: Vec<cpal::Device> = devs.collect();
            all.iter()
                .position(|d| {
                    d.name()
                        .map(|n| n.trim().eq_ignore_ascii_case(target_name.trim()))
                        .unwrap_or(false)
                })
                .or_else(|| {
                    all.iter().position(|d| {
                        d.name()
                            .map(|n| {
                                let nl = n.to_lowercase();
                                let tl = target_name.to_lowercase();
                                nl.contains(&tl) || tl.contains(&nl)
                            })
                            .unwrap_or(false)
                    })
                })
                .map(|idx| all.into_iter().nth(idx).unwrap())
        });
        if exact_or_partial.is_some() {
            return exact_or_partial;
        }
    }
    host.default_input_device()
        .or_else(|| host.input_devices().ok().and_then(|mut d| d.next()))
}

#[cfg(target_os = "windows")]
fn find_output_device(preferred: Option<&str>) -> Option<cpal::Device> {
    let host = cpal::default_host();
    if let Some(target_name) = preferred {
        let found = host.output_devices().ok().and_then(|devs| {
            let all: Vec<cpal::Device> = devs.collect();
            all.iter()
                .position(|d| {
                    d.name()
                        .map(|n| n.trim().eq_ignore_ascii_case(target_name.trim()))
                        .unwrap_or(false)
                })
                .or_else(|| {
                    all.iter().position(|d| {
                        d.name()
                            .map(|n| n.to_lowercase().contains(&target_name.to_lowercase()))
                            .unwrap_or(false)
                    })
                })
                .map(|idx| all.into_iter().nth(idx).unwrap())
        });
        if found.is_some() {
            return found;
        }
    }
    host.default_output_device()
        .or_else(|| host.output_devices().ok().and_then(|mut d| d.next()))
}

fn open_mic_monitor_stream(
    preferred: Option<&str>,
    level: Arc<AtomicU32>,
) -> (Option<Stream>, Option<String>, Option<String>) {
    let Some(dev) = find_input_device(preferred) else {
        return (None, None, Some("Kein Eingabegerät gefunden.".into()));
    };
    let name = dev.name().ok();
    let supported = match dev.default_input_config() {
        Ok(c) => c,
        Err(e) => return (None, name, Some(format!("Mikrofon-Konfiguration fehlgeschlagen: {e}"))),
    };
    let format = supported.sample_format();
    let cfg: cpal::StreamConfig = supported.into();
    match build_pcm_stream(&dev, &cfg, format, None, Some(level)) {
        Ok(stream) => (Some(stream), name, None),
        Err(e) => (None, name, Some(e)),
    }
}

fn open_speaker_loopback_monitor_stream(
    preferred: Option<&str>,
    level: Arc<AtomicU32>,
) -> (Option<Stream>, Option<String>) {
    #[cfg(target_os = "windows")]
    {
        let Some(dev) = find_output_device(preferred) else {
            return (None, None);
        };
        let name = dev.name().ok();
        let Ok(supported) = dev.default_output_config() else {
            return (None, name);
        };
        let format = supported.sample_format();
        let cfg: cpal::StreamConfig = supported.into();
        let stream = build_pcm_stream(&dev, &cfg, format, None, Some(level)).ok();
        return (stream, name);
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (preferred, level);
        (None, None)
    }
}

fn open_capture_input_stream(
    preferred: Option<&str>,
    queue: Arc<Mutex<VecDeque<f32>>>,
    level: Option<Arc<AtomicU32>>,
) -> Result<Stream, String> {
    let dev = find_input_device(preferred)
        .ok_or_else(|| "Kein Mikrofon gefunden oder nicht verbunden.".to_string())?;
    let supported = dev
        .default_input_config()
        .map_err(|e| format!("Mikrofon-Format nicht verfügbar: {e}"))?;
    let format = supported.sample_format();
    let cfg: cpal::StreamConfig = supported.into();
    build_pcm_stream(&dev, &cfg, format, Some(queue), level)
}

fn open_capture_loopback_stream(
    preferred: Option<&str>,
    queue: Arc<Mutex<VecDeque<f32>>>,
    level: Option<Arc<AtomicU32>>,
) -> Result<Stream, String> {
    #[cfg(target_os = "windows")]
    {
        let dev = find_output_device(preferred)
            .ok_or_else(|| "Kein Ausgabegerät (Lautsprecher) gefunden.".to_string())?;
        let supported = dev
            .default_output_config()
            .map_err(|e| format!("Lautsprecher-Loopback-Format nicht verfügbar: {e}"))?;
        let format = supported.sample_format();
        let cfg: cpal::StreamConfig = supported.into();
        build_pcm_stream(&dev, &cfg, format, Some(queue), level)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (preferred, queue, level);
        Err("Systemton-Loopback wird aktuell unter Windows (WASAPI) unterstützt.".into())
    }
}

/// Hilfsfunktion zum Aufräumen temporärer WAV-Dateien.
pub fn cleanup_temp_file(path: &Path) {
    let _ = std::fs::remove_file(path);
}
