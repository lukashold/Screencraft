use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{SampleFormat, Stream};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

/// Hält laufende CPAL-Streams zur Echtzeit-Pegelmessung (Mikrofon & Lautsprecher-Loopback).
pub struct AudioMonitor {
    mic_level: Arc<AtomicU32>,
    speaker_level: Arc<AtomicU32>,
    _mic_stream: Option<Stream>,
    _speaker_stream: Option<Stream>,
    active_mic_name: Option<String>,
    active_speaker_name: Option<String>,
}

pub fn list_output_devices() -> Vec<String> {
    let host = cpal::default_host();
    let Ok(devs) = host.output_devices() else {
        return Vec::new();
    };
    devs.filter_map(|d| d.name().ok()).collect()
}

impl AudioMonitor {
    pub fn new(preferred_mic: Option<&str>) -> Self {
        let mic_level = Arc::new(AtomicU32::new(0));
        let speaker_level = Arc::new(AtomicU32::new(0));

        let (mic_stream, active_mic_name) = open_mic_stream(preferred_mic, Arc::clone(&mic_level));
        let (speaker_stream, active_speaker_name) =
            open_speaker_loopback_stream(None, Arc::clone(&speaker_level));

        Self {
            mic_level,
            speaker_level,
            _mic_stream: mic_stream,
            _speaker_stream: speaker_stream,
            active_mic_name,
            active_speaker_name,
        }
    }

    pub fn switch_mic(&mut self, preferred_mic: Option<&str>) {
        if self.active_mic_name.as_deref() == preferred_mic && self._mic_stream.is_some() {
            return;
        }
        self._mic_stream = None;
        self.mic_level.store(0, Ordering::Relaxed);
        let (stream, name) = open_mic_stream(preferred_mic, Arc::clone(&self.mic_level));
        self._mic_stream = stream;
        self.active_mic_name = name;
    }

    pub fn switch_speaker(&mut self, preferred_speaker: Option<&str>, enabled: bool) {
        if !enabled {
            self._speaker_stream = None;
            self.active_speaker_name = None;
            self.speaker_level.store(0, Ordering::Relaxed);
            return;
        }
        if self.active_speaker_name.as_deref() == preferred_speaker && self._speaker_stream.is_some() {
            return;
        }
        self._speaker_stream = None;
        self.speaker_level.store(0, Ordering::Relaxed);
        let (stream, name) =
            open_speaker_loopback_stream(preferred_speaker, Arc::clone(&self.speaker_level));
        self._speaker_stream = stream;
        self.active_speaker_name = name;
    }

    pub fn mic_level(&self) -> f32 {
        let val = f32::from_bits(self.mic_level.load(Ordering::Relaxed));
        // Sanfter Abfall, falls gerade kein neuer Callback kam
        let decayed = (val * 0.88).clamp(0.0, 1.0);
        self.mic_level.store(decayed.to_bits(), Ordering::Relaxed);
        val.clamp(0.0, 1.0)
    }

    pub fn speaker_level(&self) -> f32 {
        let val = f32::from_bits(self.speaker_level.load(Ordering::Relaxed));
        let decayed = (val * 0.88).clamp(0.0, 1.0);
        self.speaker_level.store(decayed.to_bits(), Ordering::Relaxed);
        val.clamp(0.0, 1.0)
    }
}

fn update_peak(target: &AtomicU32, rms: f32) {
    // Logarithmische Skalierung für gut sichtbare Sprach-Ausschläge
    let boosted = (rms * 5.5).sqrt().clamp(0.0, 1.0);
    let prev = f32::from_bits(target.load(Ordering::Relaxed));
    let next = if boosted > prev {
        boosted
    } else {
        prev * 0.72 + boosted * 0.28
    };
    target.store(next.to_bits(), Ordering::Relaxed);
}

fn build_meter_stream(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    format: SampleFormat,
    level: Arc<AtomicU32>,
) -> Option<Stream> {
    let err_fn = |_| {};
    let stream = match format {
        SampleFormat::F32 => device.build_input_stream(
            config,
            move |data: &[f32], _| {
                if data.is_empty() {
                    return;
                }
                let sum_sq: f32 = data.iter().map(|&s| s * s).sum();
                let rms = (sum_sq / data.len() as f32).sqrt();
                update_peak(&level, rms);
            },
            err_fn,
            None,
        ),
        SampleFormat::I16 => device.build_input_stream(
            config,
            move |data: &[i16], _| {
                if data.is_empty() {
                    return;
                }
                let sum_sq: f32 = data
                    .iter()
                    .map(|&s| {
                        let f = s as f32 / i16::MAX as f32;
                        f * f
                    })
                    .sum();
                let rms = (sum_sq / data.len() as f32).sqrt();
                update_peak(&level, rms);
            },
            err_fn,
            None,
        ),
        SampleFormat::U16 => device.build_input_stream(
            config,
            move |data: &[u16], _| {
                if data.is_empty() {
                    return;
                }
                let sum_sq: f32 = data
                    .iter()
                    .map(|&s| {
                        let f = (s as f32 - 32768.0) / 32768.0;
                        f * f
                    })
                    .sum();
                let rms = (sum_sq / data.len() as f32).sqrt();
                update_peak(&level, rms);
            },
            err_fn,
            None,
        ),
        _ => return None,
    }
    .ok()?;

    stream.play().ok()?;
    Some(stream)
}

fn open_mic_stream(preferred: Option<&str>, level: Arc<AtomicU32>) -> (Option<Stream>, Option<String>) {
    let host = cpal::default_host();
    let device = if let Some(target_name) = preferred {
        host.input_devices()
            .ok()
            .and_then(|mut devs| {
                devs.find(|d| {
                    d.name()
                        .map(|n| n.eq_ignore_ascii_case(target_name) || n.contains(target_name))
                        .unwrap_or(false)
                })
            })
            .or_else(|| host.default_input_device())
    } else {
        host.default_input_device()
    };

    let Some(dev) = device else {
        return (None, None);
    };
    let name = dev.name().ok();
    let Ok(supported) = dev.default_input_config() else {
        return (None, name);
    };
    let format = supported.sample_format();
    let cfg: cpal::StreamConfig = supported.into();
    let stream = build_meter_stream(&dev, &cfg, format, level);
    (stream, name)
}

fn open_speaker_loopback_stream(
    preferred: Option<&str>,
    level: Arc<AtomicU32>,
) -> (Option<Stream>, Option<String>) {
    #[cfg(target_os = "windows")]
    {
        let host = cpal::default_host();
        let device = if let Some(target_name) = preferred {
            host.output_devices()
                .ok()
                .and_then(|mut devs| {
                    devs.find(|d| {
                        d.name()
                            .map(|n| n.eq_ignore_ascii_case(target_name) || n.contains(target_name))
                            .unwrap_or(false)
                    })
                })
                .or_else(|| host.default_output_device())
        } else {
            host.default_output_device()
        };
        let Some(dev) = device else {
            return (None, None);
        };
        let name = dev.name().ok();
        let Ok(supported) = dev.default_output_config() else {
            return (None, name);
        };
        let format = supported.sample_format();
        let cfg: cpal::StreamConfig = supported.into();
        let stream = build_meter_stream(&dev, &cfg, format, level);
        return (stream, name);
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (preferred, level);
        (None, None)
    }
}
