#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod audio_meter;
mod border_overlay;
mod i18n;
mod icons;
mod recorder;
mod video_editor;
mod webcam_preview;

use audio_meter::{default_input_device_name, list_output_devices, AudioCaptureConfig, AudioMonitor};
use border_overlay::{BorderOverlay, OverlayBridge, OverlayEvent, OverlaySnapshot};
use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, FontId, Frame, Key, Layout, Margin, RichText,
    ScrollArea, Sense, Stroke, Vec2,
};
use i18n::{strings, Language};
use icons::{
    draw_brand_emblem, draw_camera_icon, draw_checkmark_icon, draw_chevron, draw_cross_icon,
    draw_gamepad_icon, draw_hdmi_icon, draw_mic_icon, draw_monitor_icon, draw_mouse_click_icon,
    draw_mute_circle_icon, draw_pause_icon, draw_sliders_icon, draw_speaker_icon,
    draw_text_t_icon, draw_vertical_vu_meter, draw_webcam_icon,
};
use recorder::{
    capture_target_rgba, combined_monitors_bounds, detect_dshow_devices, detect_monitors,
    detect_supported_codecs, ffmpeg_available, ffmpeg_location_label, start_audio_recording,
    start_recording, take_screenshot_area, CaptureMode, DshowDevices, MonitorInfo, MonitorTarget,
    RecordConfig, RecordingSession, RegionRect, ShotFormat, VideoCodec, WebcamCorner,
    WebcamOverlayConfig,
};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};
use video_editor::{
    spawn_export, spawn_extra_waveform, spawn_load_video, spawn_preview_frame, AudioMixMode,
    CensorRegion, CensorStyle, EditorAsyncSlots, ExportRequest, PREVIEW_H as ED_PREVIEW_H,
    PREVIEW_W as ED_PREVIEW_W, THUMB_H, THUMB_W,
};
use webcam_preview::{WebcamPreview, PREVIEW_H, PREVIEW_W};

// Eigenständiges Screencraft-Farbschema (Obsidian Slate & Electric Teal)
const BG_WINDOW: Color32 = Color32::from_rgb(18, 21, 27);
const BG_HEADER: Color32 = Color32::from_rgb(22, 26, 34);
const BG_TOOLBAR: Color32 = Color32::from_rgb(25, 30, 39);
const BG_STRIP: Color32 = Color32::from_rgb(21, 25, 33);
const BG_SIDEBAR: Color32 = Color32::from_rgb(22, 26, 34);
const BG_PANEL: Color32 = Color32::from_rgb(17, 20, 26);
const BG_CARD: Color32 = Color32::from_rgb(27, 32, 42);
const BG_TILE: Color32 = Color32::from_rgb(35, 42, 55);
const BG_TILE_HOVER: Color32 = Color32::from_rgb(47, 56, 72);
const BG_HOVER: Color32 = Color32::from_rgb(41, 49, 63);
const ACCENT_BLUE: Color32 = Color32::from_rgb(20, 184, 166); // Screencraft Signature Teal
const ACCENT_BLUE_DARK: Color32 = Color32::from_rgb(13, 148, 136);
const ICON_LIGHT: Color32 = Color32::from_rgb(214, 222, 232);
const ICON_DIM: Color32 = Color32::from_rgb(104, 115, 132);
const REC_RED: Color32 = Color32::from_rgb(239, 68, 68);
const REC_RED_ACTIVE: Color32 = Color32::from_rgb(185, 28, 28);
const PAUSE_AMBER: Color32 = Color32::from_rgb(245, 158, 11);
const TEXT_PRIMARY: Color32 = Color32::from_rgb(238, 242, 248);
const TEXT_MUTED: Color32 = Color32::from_rgb(144, 156, 174);
const BORDER_SUBTLE: Color32 = Color32::from_rgb(46, 54, 68);
const STATUS_OK: Color32 = Color32::from_rgb(52, 211, 153);
const STATUS_ERR: Color32 = Color32::from_rgb(248, 113, 113);

#[derive(Clone, Copy, PartialEq, Eq)]
enum SidebarPage {
    Start,
    Schnitt,
    Allgemein,
    Video,
    Bild,
    Ueber,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum StartTab {
    Aufnahme,
    Videos,
    Bilder,
    Audios,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SortOrder {
    Datum,
    Name,
    Groesse,
}

impl SortOrder {
    fn next(self) -> Self {
        match self {
            Self::Datum => Self::Name,
            Self::Name => Self::Groesse,
            Self::Groesse => Self::Datum,
        }
    }
}

#[derive(Clone)]
struct MediaEntry {
    name: String,
    path: PathBuf,
    size_bytes: u64,
    modified: SystemTime,
}

struct StatusMessage {
    text: String,
    is_error: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SettingsTab {
    Ton,
    Webcam,
    Maus,
    Tastendruck,
    Logo,
    Text,
    Optionen,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum EditorInspectorTab {
    Zensur,
    Tonspur,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TimelineDragKind {
    None,
    Playhead,
    TrimStart,
    TrimEnd,
}

struct VideoEditorState {
    path: Option<PathBuf>,
    loading: bool,
    exporting: bool,
    duration_sec: f64,
    video_w: u32,
    video_h: u32,
    has_audio: bool,

    start_sec: f64,
    end_sec: f64,
    playhead_sec: f64,
    playing: bool,
    last_play_tick: Instant,
    zoom: f32,
    timeline_drag: TimelineDragKind,

    preview_tex: Option<egui::TextureHandle>,
    preview_req_id: u64,
    last_requested_sec: f64,
    thumb_textures: Vec<egui::TextureHandle>,
    waveform: Vec<f32>,

    inspector_tab: EditorInspectorTab,
    new_censor_style: CensorStyle,
    censors: Vec<CensorRegion>,
    censor_drag_start: Option<egui::Pos2>,
    censor_drag_cur: Option<egui::Pos2>,

    audio_mode: AudioMixMode,
    original_volume_pct: u32,
    extra_audio_path: Option<PathBuf>,
    extra_waveform: Vec<f32>,
    extra_volume_pct: u32,

    async_slots: Arc<EditorAsyncSlots>,
}

impl VideoEditorState {
    fn new() -> Self {
        Self {
            path: None,
            loading: false,
            exporting: false,
            duration_sec: 10.0,
            video_w: 1920,
            video_h: 1080,
            has_audio: false,
            start_sec: 0.0,
            end_sec: 10.0,
            playhead_sec: 0.0,
            playing: false,
            last_play_tick: Instant::now(),
            zoom: 1.0,
            timeline_drag: TimelineDragKind::None,
            preview_tex: None,
            preview_req_id: 0,
            last_requested_sec: -1.0,
            thumb_textures: Vec::new(),
            waveform: Vec::new(),
            inspector_tab: EditorInspectorTab::Zensur,
            new_censor_style: CensorStyle::Blur,
            censors: Vec::new(),
            censor_drag_start: None,
            censor_drag_cur: None,
            audio_mode: AudioMixMode::KeepOriginal,
            original_volume_pct: 100,
            extra_audio_path: None,
            extra_waveform: Vec::new(),
            extra_volume_pct: 80,
            async_slots: Arc::new(EditorAsyncSlots::default()),
        }
    }

    fn load_file(&mut self, path: PathBuf) {
        self.path = Some(path.clone());
        self.loading = true;
        self.playing = false;
        self.preview_tex = None;
        self.thumb_textures.clear();
        self.waveform.clear();
        self.censors.clear();
        self.censor_drag_start = None;
        self.censor_drag_cur = None;
        self.zoom = 1.0;
        self.playhead_sec = 0.0;
        self.last_requested_sec = 0.0;
        spawn_load_video(path, Arc::clone(&self.async_slots));
    }

    fn request_preview_at(&mut self, sec: f64) {
        let clamped = sec.clamp(0.0, self.duration_sec.max(0.1));
        self.playhead_sec = clamped;
        if (clamped - self.last_requested_sec).abs() < 0.06 {
            return;
        }
        if let Some(ref path) = self.path {
            self.last_requested_sec = clamped;
            self.preview_req_id = self.preview_req_id.wrapping_add(1);
            spawn_preview_frame(
                path.clone(),
                clamped,
                self.preview_req_id,
                Arc::clone(&self.async_slots),
            );
        }
    }
}

struct RegionPickerState {
    texture: egui::TextureHandle,
    img_w: u32,
    img_h: u32,
    drag_start: Option<egui::Pos2>,
    drag_current: Option<egui::Pos2>,
}

struct ScreencraftApp {
    lang: Language,
    page: SidebarPage,
    start_tab: StartTab,
    sort_order: SortOrder,
    body_collapsed: bool,
    expanded_window_height: f32,
    available_codecs: Vec<VideoCodec>,

    monitors: Vec<MonitorInfo>,
    monitor_target: MonitorTarget,
    show_red_border: bool,
    border_overlay: BorderOverlay,
    overlay_bridge: Arc<OverlayBridge>,
    dshow: DshowDevices,
    output_devices: Vec<String>,
    selected_speaker: Option<usize>,
    speaker_enabled: bool,
    speaker_volume_pct: u32,
    selected_audio: Option<usize>,
    mic_volume_pct: u32,
    selected_video: Option<usize>,
    mic_enabled: bool,
    webcam_pip_enabled: bool,
    webcam_corner: WebcamCorner,
    webcam_size_pct: u32,
    text_overlay_enabled: bool,
    overlay_text: String,

    show_overlay_popup: bool,
    show_region_modal: bool,
    show_timer_modal: bool,
    show_webcam_modal: bool,
    show_record_settings: bool,
    settings_tab: SettingsTab,
    mouse_show_cursor: bool,
    mouse_cursor_size: u32,
    mouse_click_effects: bool,
    mouse_highlight: bool,
    mouse_highlight_opacity: u32,
    mouse_left_color: Color32,
    mouse_right_color: Color32,
    mouse_highlight_color: Color32,
    region_picker: Option<RegionPickerState>,

    audio_monitor: AudioMonitor,
    webcam_preview: WebcamPreview,
    webcam_texture: Option<egui::TextureHandle>,
    webcam_texture_seq: u64,

    capture_mode: CaptureMode,
    region: RegionRect,
    output_dir: PathBuf,
    fps: u32,
    crf: u32,
    codec: VideoCodec,
    shot_format: ShotFormat,
    ffmpeg_ok: bool,
    ffmpeg_info: Option<String>,

    auto_stop_enabled: bool,
    auto_stop_seconds: u64,

    entries: Vec<MediaEntry>,
    selected_entry: Option<usize>,
    status: StatusMessage,
    editor: VideoEditorState,
}

impl ScreencraftApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        apply_dark_theme(&cc.egui_ctx);

        let default_dir = dirs::document_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("Screencraft");
        let _ = std::fs::create_dir_all(&default_dir);

        let monitors = detect_monitors();
        let dshow = detect_dshow_devices();
        let output_devices = list_output_devices();
        let ffmpeg_ok = ffmpeg_available();
        let ffmpeg_info = ffmpeg_location_label();
        let available_codecs = detect_supported_codecs().to_vec();
        let initial_codec = available_codecs
            .first()
            .copied()
            .unwrap_or(VideoCodec::HevcCpu);

        let default_region = monitors
            .first()
            .map(|m| RegionRect {
                x: 0,
                y: 0,
                width: (m.width / 2).max(640).min(m.width),
                height: (m.height / 2).max(360).min(m.height),
            })
            .unwrap_or(RegionRect {
                x: 0,
                y: 0,
                width: 1280,
                height: 720,
            });

        let selected_audio = if dshow.audio_devices.is_empty() {
            None
        } else {
            default_input_device_name()
                .and_then(|def| {
                    dshow
                        .audio_devices
                        .iter()
                        .position(|n| n.eq_ignore_ascii_case(&def))
                })
                .or(Some(0))
        };
        let selected_video = if dshow.video_devices.is_empty() {
            None
        } else {
            Some(0)
        };
        let initial_mic_name = selected_audio
            .and_then(|i| dshow.audio_devices.get(i))
            .map(String::as_str);
        let audio_monitor = AudioMonitor::new(initial_mic_name);

        let status = if ffmpeg_ok {
            StatusMessage {
                text: "So nehmen Sie gleichzeitig Ihr Gesicht, Mikrofon und den Computerbildschirm auf".into(),
                is_error: false,
            }
        } else {
            StatusMessage {
                text: "FFmpeg nicht gefunden! Verwende den aktuellen Screencraft-Installer oder: winget install Gyan.FFmpeg".into(),
                is_error: true,
            }
        };

        let overlay_bridge = Arc::new(OverlayBridge::new());
        let border_overlay = BorderOverlay::new(Arc::clone(&overlay_bridge));
        border_overlay.set_egui_ctx(cc.egui_ctx.clone());

        let mut app = Self {
            lang: Language::De,
            page: SidebarPage::Start,
            start_tab: StartTab::Videos,
            sort_order: SortOrder::Datum,
            body_collapsed: false,
            expanded_window_height: 640.0,
            available_codecs,
            monitors,
            monitor_target: MonitorTarget::Single(0),
            show_red_border: true,
            border_overlay,
            overlay_bridge,
            dshow,
            output_devices,
            selected_speaker: None,
            speaker_enabled: true,
            speaker_volume_pct: 100,
            selected_audio,
            mic_volume_pct: 100,
            selected_video,
            mic_enabled: selected_audio.is_some(),
            webcam_pip_enabled: false,
            webcam_corner: WebcamCorner::BottomRight,
            webcam_size_pct: 22,
            text_overlay_enabled: false,
            overlay_text: "Screencraft".into(),
            show_overlay_popup: false,
            show_region_modal: false,
            show_timer_modal: false,
            show_webcam_modal: false,
            show_record_settings: false,
            settings_tab: SettingsTab::Ton,
            mouse_show_cursor: true,
            mouse_cursor_size: 100,
            mouse_click_effects: false,
            mouse_highlight: false,
            mouse_highlight_opacity: 25,
            mouse_left_color: REC_RED,
            mouse_right_color: ACCENT_BLUE,
            mouse_highlight_color: Color32::from_rgb(255, 224, 66),
            region_picker: None,
            audio_monitor,
            webcam_preview: WebcamPreview::new(),
            webcam_texture: None,
            webcam_texture_seq: 0,
            capture_mode: CaptureMode::ScreenFullscreen,
            region: default_region,
            output_dir: default_dir,
            fps: 30,
            crf: 26,
            codec: initial_codec,
            shot_format: ShotFormat::WebP,
            ffmpeg_ok,
            ffmpeg_info,
            auto_stop_enabled: false,
            auto_stop_seconds: 300,
            entries: Vec::new(),
            selected_entry: None,
            status,
            editor: VideoEditorState::new(),
        };
        app.refresh_entries();
        app
    }

    fn set_status(&mut self, text: impl Into<String>, is_error: bool) {
        self.status = StatusMessage {
            text: text.into(),
            is_error,
        };
    }

    fn refresh_devices(&mut self) {
        self.monitors = detect_monitors();
        if let MonitorTarget::Single(idx) = self.monitor_target {
            if idx >= self.monitors.len() {
                self.monitor_target = MonitorTarget::Single(0);
            }
        }
        self.dshow = detect_dshow_devices();
        self.output_devices = list_output_devices();
        if self.selected_speaker.is_some_and(|i| i >= self.output_devices.len()) {
            self.selected_speaker = None;
        }
        if self.selected_audio.is_none() || self.selected_audio.is_some_and(|i| i >= self.dshow.audio_devices.len()) {
            self.selected_audio = if self.dshow.audio_devices.is_empty() {
                None
            } else {
                default_input_device_name()
                    .and_then(|def| {
                        self.dshow
                            .audio_devices
                            .iter()
                            .position(|n| n.eq_ignore_ascii_case(&def))
                    })
                    .or(Some(0))
            };
        }
        if self.selected_video.is_none() || self.selected_video.is_some_and(|i| i >= self.dshow.video_devices.len()) {
            self.selected_video = self.dshow.video_devices.first().map(|_| 0);
        }
        let mic_name = self.selected_mic_name();
        self.audio_monitor.switch_mic(mic_name.as_deref());
        let sp_name = self
            .selected_speaker
            .and_then(|i| self.output_devices.get(i))
            .cloned();
        self.audio_monitor
            .switch_speaker(sp_name.as_deref(), self.speaker_enabled);
        self.ffmpeg_ok = ffmpeg_available();
        self.ffmpeg_info = ffmpeg_location_label();
    }

    fn target_bounds(&self) -> (i32, i32, u32, u32) {
        match self.monitor_target {
            MonitorTarget::Single(idx) => self
                .monitors
                .get(idx)
                .map(|m| (m.x, m.y, m.width, m.height))
                .unwrap_or((0, 0, 1920, 1080)),
            MonitorTarget::All => combined_monitors_bounds(&self.monitors),
        }
    }

    fn is_recording(&self) -> bool {
        self.overlay_bridge
            .session
            .lock()
            .map(|g| g.is_some())
            .unwrap_or(false)
    }

    fn is_paused(&self) -> bool {
        self.overlay_bridge
            .session
            .lock()
            .ok()
            .and_then(|g| g.as_ref().map(|s| s.is_paused()))
            .unwrap_or(false)
    }

    fn supports_pause(&self) -> bool {
        self.overlay_bridge
            .session
            .lock()
            .ok()
            .and_then(|g| g.as_ref().map(|s| s.supports_pause))
            .unwrap_or(false)
    }

    fn session_elapsed(&self) -> Duration {
        self.overlay_bridge
            .session
            .lock()
            .ok()
            .and_then(|g| g.as_ref().map(|s| s.elapsed()))
            .unwrap_or(Duration::ZERO)
    }

    fn toggle_session_pause(&mut self) {
        if let Ok(mut g) = self.overlay_bridge.session.lock() {
            if let Some(ref mut s) = *g {
                s.toggle_pause();
            }
        }
    }

    fn take_session(&mut self) -> Option<RecordingSession> {
        self.overlay_bridge
            .session
            .lock()
            .ok()
            .and_then(|mut g| g.take())
    }

    fn set_session(&mut self, session: RecordingSession) {
        if let Ok(mut g) = self.overlay_bridge.session.lock() {
            *g = Some(session);
        }
    }

    fn build_record_config(&self) -> RecordConfig {
        let effective_mode = match self.capture_mode {
            CaptureMode::ScreenRegion(_) => CaptureMode::ScreenRegion(self.region),
            other => other,
        };
        RecordConfig {
            monitor_target: self.monitor_target,
            output_dir: self.output_dir.clone(),
            fps: self.fps,
            crf: self.crf,
            codec: self.codec,
            capture_mode: effective_mode,
            audio: self.build_audio_capture_config(),
            video_device: self.active_video_device(),
            webcam_pip: self.active_webcam_pip(),
            overlay_text: if self.text_overlay_enabled {
                Some(self.overlay_text.clone())
            } else {
                None
            },
        }
    }

    fn sync_overlay_snapshot(&self) {
        if self.is_recording() {
            return;
        }
        let snap = OverlaySnapshot {
            record_config: self.build_record_config(),
            shot_format: self.shot_format,
            target_bounds: self.target_bounds(),
        };
        if let Ok(mut slot) = self.overlay_bridge.snapshot.lock() {
            *slot = Some(snap);
        }
    }

    fn handle_overlay_events(&mut self) {
        let pending = self
            .overlay_bridge
            .pending_status
            .lock()
            .ok()
            .and_then(|mut st| st.take());
        if let Some((msg, is_err, saved_path)) = pending {
            if let Some(path) = saved_path {
                let ext = path
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(|e| e.to_ascii_lowercase())
                    .unwrap_or_default();
                self.start_tab = match ext.as_str() {
                    "webp" | "png" | "jpg" | "jpeg" => StartTab::Bilder,
                    "m4a" | "wav" => StartTab::Audios,
                    _ => StartTab::Videos,
                };
                self.refresh_entries();
                if let Some(idx) = self.entries.iter().position(|e| e.path == path) {
                    self.selected_entry = Some(idx);
                }
            }
            self.set_status(msg, is_err);
        }

        for ev in self.border_overlay.drain_events() {
            match ev {
                OverlayEvent::StartRecord => {
                    if !self.is_recording() {
                        self.toggle_recording();
                    }
                }
                OverlayEvent::StopRecord => {
                    if self.is_recording() {
                        self.toggle_recording();
                    }
                }
                OverlayEvent::TogglePause => self.toggle_session_pause(),
                OverlayEvent::Screenshot => self.capture_screenshot(),
                OverlayEvent::CloseRegion => {
                    if !self.is_recording() {
                        self.capture_mode = CaptureMode::ScreenFullscreen;
                        self.set_status("Zurück im Vollbildmodus.", false);
                    }
                }
                OverlayEvent::UpdateRegion {
                    x,
                    y,
                    width,
                    height,
                } => {
                    if !self.is_recording() {
                        let (bx, by, bw, bh) = self.target_bounds();
                        let new_w = (width.max(64) as u32).min(bw);
                        let new_h = (height.max(64) as u32).min(bh);
                        let max_x = bw.saturating_sub(new_w);
                        let max_y = bh.saturating_sub(new_h);
                        self.region.width = new_w;
                        self.region.height = new_h;
                        self.region.x = (x - bx).max(0).min(max_x as i32) as u32;
                        self.region.y = (y - by).max(0).min(max_y as i32) as u32;
                        if matches!(self.capture_mode, CaptureMode::ScreenRegion(_)) {
                            self.capture_mode = CaptureMode::ScreenRegion(self.region);
                        }
                    }
                }
            }
        }
    }

    fn sync_border_overlay(&mut self) {
        if !self.show_red_border
            || self.region_picker.is_some()
            || self.capture_mode == CaptureMode::Device
        {
            self.border_overlay.set_state(None, false, false, false);
            return;
        }
        let is_rec = self.is_recording();
        let is_paused = self.is_paused();
        let (bx, by, bw, bh) = self.target_bounds();
        let (rect, is_region) = match self.capture_mode {
            CaptureMode::ScreenRegion(_) => (
                (
                    bx + self.region.x as i32,
                    by + self.region.y as i32,
                    self.region.width.min(bw) as i32,
                    self.region.height.min(bh) as i32,
                ),
                true,
            ),
            _ => ((bx, by, bw as i32, bh as i32), false),
        };
        self.border_overlay
            .set_state(Some(rect), is_rec, is_paused, is_region);
    }

    fn selected_mic_name(&self) -> Option<String> {
        self.selected_audio
            .and_then(|i| self.dshow.audio_devices.get(i))
            .cloned()
    }

    fn selected_speaker_name(&self) -> Option<String> {
        self.selected_speaker
            .and_then(|i| self.output_devices.get(i))
            .cloned()
    }

    fn build_audio_capture_config(&self) -> AudioCaptureConfig {
        let mic = if self.mic_enabled {
            Some(self.selected_mic_name())
        } else {
            None
        };
        #[cfg(target_os = "windows")]
        let speaker = if self.speaker_enabled {
            Some(self.selected_speaker_name())
        } else {
            None
        };
        #[cfg(not(target_os = "windows"))]
        let speaker = None;

        AudioCaptureConfig {
            mic,
            mic_volume_pct: self.mic_volume_pct,
            speaker,
            speaker_volume_pct: self.speaker_volume_pct,
            mic_level_meter: Some(self.audio_monitor.mic_level_arc()),
            speaker_level_meter: Some(self.audio_monitor.speaker_level_arc()),
        }
    }

    fn resume_audio_monitor(&mut self) {
        let mic_name = self.selected_mic_name();
        let sp_name = self.selected_speaker_name();
        self.audio_monitor.resume_after_recording(
            mic_name.as_deref(),
            sp_name.as_deref(),
            self.speaker_enabled,
        );
    }

    fn active_video_device(&self) -> Option<String> {
        self.selected_video
            .and_then(|i| self.dshow.video_devices.get(i))
            .cloned()
    }

    fn active_webcam_pip(&self) -> Option<WebcamOverlayConfig> {
        if !self.webcam_pip_enabled || self.capture_mode == CaptureMode::Device {
            return None;
        }
        let device_name = self.active_video_device()?;
        Some(WebcamOverlayConfig {
            device_name,
            position: self.webcam_corner,
            width_percent: self.webcam_size_pct,
        })
    }

    fn refresh_entries(&mut self) {
        let mut list = Vec::new();
        if let Ok(read_dir) = std::fs::read_dir(&self.output_dir) {
            for entry in read_dir.flatten() {
                let path = entry.path();
                if !path.is_file() {
                    continue;
                }
                let ext = path
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(|e| e.to_ascii_lowercase())
                    .unwrap_or_default();

                let matches = match self.start_tab {
                    StartTab::Aufnahme | StartTab::Videos => {
                        matches!(ext.as_str(), "mp4" | "mkv" | "webm" | "mov" | "avi")
                    }
                    StartTab::Bilder => {
                        matches!(ext.as_str(), "webp" | "png" | "jpg" | "jpeg")
                    }
                    StartTab::Audios => {
                        matches!(ext.as_str(), "mp3" | "wav" | "m4a" | "ogg" | "flac")
                    }
                };
                if !matches {
                    continue;
                }

                let meta = entry.metadata().ok();
                let size_bytes = meta.as_ref().map(|m| m.len()).unwrap_or(0);
                let modified = meta
                    .and_then(|m| m.modified().ok())
                    .unwrap_or(SystemTime::UNIX_EPOCH);
                let name = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("unbekannt")
                    .to_string();

                list.push(MediaEntry {
                    name,
                    path,
                    size_bytes,
                    modified,
                });
            }
        }

        match self.sort_order {
            SortOrder::Datum => list.sort_by(|a, b| b.modified.cmp(&a.modified)),
            SortOrder::Name => {
                list.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            }
            SortOrder::Groesse => list.sort_by(|a, b| b.size_bytes.cmp(&a.size_bytes)),
        }

        self.entries = list;
        if let Some(sel) = self.selected_entry {
            if sel >= self.entries.len() {
                self.selected_entry = None;
            }
        }
    }

    fn toggle_recording(&mut self) {
        if let Some(session) = self.take_session() {
            let result = session.stop();
            self.resume_audio_monitor();
            match result {
                Ok(path) => {
                    let is_audio = path
                        .extension()
                        .and_then(|e| e.to_str())
                        .is_some_and(|e| {
                            e.eq_ignore_ascii_case("m4a") || e.eq_ignore_ascii_case("wav")
                        });
                    self.start_tab = if is_audio {
                        StartTab::Audios
                    } else {
                        StartTab::Videos
                    };
                    self.refresh_entries();
                    if let Some(idx) = self.entries.iter().position(|e| e.path == path) {
                        self.selected_entry = Some(idx);
                    }
                    self.set_status(
                        format!("Aufnahme gespeichert: {}", display_name(&path)),
                        false,
                    );
                }
                Err(err) => {
                    self.set_status(err, true);
                }
            }
            return;
        }

        if self.webcam_preview.is_active() {
            self.webcam_preview.stop();
            self.webcam_texture = None;
            std::thread::sleep(Duration::from_millis(180));
        }

        let config = self.build_record_config();
        let has_cam_pip = config.webcam_pip.is_some();
        let wants_mic = config.audio.mic.is_some();
        let wants_speaker = config.audio.speaker.is_some();

        if config.audio.is_enabled() {
            self.audio_monitor.suspend_for_recording();
        }

        match start_recording(config) {
            Ok(session) => {
                let mut extras = Vec::new();
                if wants_mic {
                    extras.push("Mikrofon");
                }
                if wants_speaker {
                    extras.push("Systemton");
                }
                if has_cam_pip {
                    extras.push("Webcam-PiP");
                }
                let extra_txt = if extras.is_empty() {
                    String::new()
                } else {
                    format!(" + {}", extras.join(" + "))
                };
                self.set_status(
                    format!(
                        "Aufnahme läuft ({}{extra_txt}, {} FPS, CRF {})...",
                        self.codec.short_label(),
                        self.fps,
                        self.crf
                    ),
                    false,
                );
                self.set_session(session);
            }
            Err(err) => {
                self.resume_audio_monitor();
                self.set_status(err, true);
            }
        }
    }

    fn toggle_audio_only_recording(&mut self) {
        if self.is_recording() {
            self.toggle_recording();
            return;
        }
        let mut audio_cfg = self.build_audio_capture_config();
        if !audio_cfg.is_enabled() {
            audio_cfg.mic = Some(self.selected_mic_name());
        }
        let label = self
            .selected_mic_name()
            .unwrap_or_else(|| "Standard-Mikrofon".to_string());

        self.audio_monitor.suspend_for_recording();
        match start_audio_recording(&self.output_dir, audio_cfg) {
            Ok(session) => {
                self.set_session(session);
                self.set_status(format!("Audio-Aufnahme läuft ({label})..."), false);
            }
            Err(err) => {
                self.resume_audio_monitor();
                self.set_status(err, true);
            }
        }
    }

    fn capture_screenshot(&mut self) {
        let region = match self.capture_mode {
            CaptureMode::ScreenRegion(_) => Some(self.region),
            _ => None,
        };
        match take_screenshot_area(
            self.monitor_target,
            &self.output_dir,
            self.shot_format,
            region,
        ) {
            Ok(path) => {
                self.start_tab = StartTab::Bilder;
                self.refresh_entries();
                if let Some(idx) = self.entries.iter().position(|e| e.path == path) {
                    self.selected_entry = Some(idx);
                }
                self.set_status(
                    format!("Screenshot gespeichert: {}", display_name(&path)),
                    false,
                );
            }
            Err(err) => self.set_status(err, true),
        }
    }

    fn choose_output_dir(&mut self) {
        if let Some(folder) = rfd::FileDialog::new()
            .set_directory(&self.output_dir)
            .pick_folder()
        {
            self.output_dir = folder;
            self.selected_entry = None;
            self.refresh_entries();
            self.set_status(
                format!("Ausgabeordner: {}", self.output_dir.display()),
                false,
            );
        }
    }

    fn open_output_dir(&mut self) {
        let _ = std::fs::create_dir_all(&self.output_dir);
        if let Err(err) = opener::open(&self.output_dir) {
            self.set_status(format!("Ordner konnte nicht geöffnet werden: {err}"), true);
        }
    }

    fn selected_entry_path(&self) -> Option<PathBuf> {
        self.selected_entry
            .and_then(|idx| self.entries.get(idx))
            .map(|e| e.path.clone())
    }

    fn open_trim_modal(&mut self, path_override: Option<PathBuf>) {
        let target = path_override
            .or_else(|| self.selected_entry_path())
            .filter(|p| {
                p.extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| {
                        matches!(
                            e.to_ascii_lowercase().as_str(),
                            "mp4" | "mkv" | "webm" | "mov" | "avi"
                        )
                    })
            });
        self.page = SidebarPage::Schnitt;
        if let Some(p) = target {
            if self.editor.path.as_ref() != Some(&p) {
                self.editor.load_file(p);
            }
        } else if self.editor.path.is_none() {
            // Automatisch das neueste Video im Ausgabeordner vorladen, falls vorhanden
            if let Ok(rd) = std::fs::read_dir(&self.output_dir) {
                let mut vids: Vec<(SystemTime, PathBuf)> = rd
                    .flatten()
                    .map(|e| e.path())
                    .filter(|p| {
                        p.is_file()
                            && p.extension()
                                .and_then(|e| e.to_str())
                                .is_some_and(|e| {
                                    matches!(
                                        e.to_ascii_lowercase().as_str(),
                                        "mp4" | "mkv" | "webm" | "mov"
                                    )
                                })
                    })
                    .map(|p| {
                        let m = p
                            .metadata()
                            .and_then(|md| md.modified())
                            .unwrap_or(SystemTime::UNIX_EPOCH);
                        (m, p)
                    })
                    .collect();
                vids.sort_by(|a, b| b.0.cmp(&a.0));
                if let Some((_, newest)) = vids.into_iter().next() {
                    self.editor.load_file(newest);
                }
            }
        }
    }

    fn poll_video_editor_async(&mut self, ctx: &egui::Context) {
        let loaded = self
            .editor
            .async_slots
            .loaded_video
            .lock()
            .ok()
            .and_then(|mut g| g.take());
        if let Some(res) = loaded {
            self.editor.loading = false;
            match res {
                Ok(assets) => {
                    self.editor.path = Some(assets.path);
                    self.editor.duration_sec = assets.meta.duration_sec;
                    self.editor.video_w = assets.meta.width;
                    self.editor.video_h = assets.meta.height;
                    self.editor.has_audio = assets.meta.has_audio;
                    self.editor.start_sec = 0.0;
                    self.editor.end_sec = assets.meta.duration_sec;
                    self.editor.playhead_sec = 0.0;
                    self.editor.last_requested_sec = 0.0;
                    self.editor.waveform = assets.waveform;

                    if let Some(rgba) = assets.first_frame_rgba {
                        let img = egui::ColorImage::from_rgba_unmultiplied(
                            [ED_PREVIEW_W, ED_PREVIEW_H],
                            &rgba,
                        );
                        self.editor.preview_tex = Some(ctx.load_texture(
                            "editor_preview_frame",
                            img,
                            egui::TextureOptions::LINEAR,
                        ));
                    }

                    self.editor.thumb_textures = assets
                        .thumbs_rgba
                        .into_iter()
                        .enumerate()
                        .map(|(i, rgba)| {
                            let img = egui::ColorImage::from_rgba_unmultiplied(
                                [THUMB_W, THUMB_H],
                                &rgba,
                            );
                            ctx.load_texture(
                                format!("editor_thumb_{i}"),
                                img,
                                egui::TextureOptions::LINEAR,
                            )
                        })
                        .collect();
                }
                Err(err) => {
                    self.set_status(err, true);
                }
            }
        }

        let new_frame = self
            .editor
            .async_slots
            .preview_frame
            .lock()
            .ok()
            .and_then(|mut g| g.take());
        if let Some((_id, rgba)) = new_frame {
            let img = egui::ColorImage::from_rgba_unmultiplied([ED_PREVIEW_W, ED_PREVIEW_H], &rgba);
            match self.editor.preview_tex.as_mut() {
                Some(tex) => tex.set(img, egui::TextureOptions::LINEAR),
                None => {
                    self.editor.preview_tex = Some(ctx.load_texture(
                        "editor_preview_frame",
                        img,
                        egui::TextureOptions::LINEAR,
                    ));
                }
            }
        }

        let extra_wf = self
            .editor
            .async_slots
            .extra_waveform
            .lock()
            .ok()
            .and_then(|mut g| g.take());
        if let Some((p, wf)) = extra_wf {
            if self.editor.extra_audio_path.as_ref() == Some(&p) {
                self.editor.extra_waveform = wf;
            }
        }

        let export_res = self
            .editor
            .async_slots
            .export_result
            .lock()
            .ok()
            .and_then(|mut g| g.take());
        if let Some(res) = export_res {
            self.editor.exporting = false;
            match res {
                Ok(out_path) => {
                    self.start_tab = StartTab::Videos;
                    self.refresh_entries();
                    if let Some(idx) = self.entries.iter().position(|e| e.path == out_path) {
                        self.selected_entry = Some(idx);
                    }
                    self.set_status(
                        format!("Exportiert: {}", display_name(&out_path)),
                        false,
                    );
                }
                Err(err) => self.set_status(err, true),
            }
        }

        if self.editor.playing {
            let dt = self.editor.last_play_tick.elapsed().as_secs_f64();
            if dt >= 0.14 {
                self.editor.last_play_tick = Instant::now();
                let next = self.editor.playhead_sec + dt;
                if next >= self.editor.end_sec {
                    self.editor.playing = false;
                    self.editor.request_preview_at(self.editor.start_sec);
                } else {
                    self.editor.request_preview_at(next);
                }
            }
            ctx.request_repaint_after(Duration::from_millis(60));
        } else if self.editor.loading || self.editor.exporting {
            ctx.request_repaint_after(Duration::from_millis(80));
        }
    }

    fn start_region_picker(&mut self, ctx: &egui::Context) {
        if self.is_recording() {
            return;
        }
        self.border_overlay.set_state(None, false, false, false);
        match capture_target_rgba(self.monitor_target) {
            Ok((w, h, rgba)) => {
                let color_img =
                    egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &rgba);
                let texture = ctx.load_texture(
                    "region_picker_bg",
                    color_img,
                    egui::TextureOptions::LINEAR,
                );
                self.show_region_modal = false;
                self.region_picker = Some(RegionPickerState {
                    texture,
                    img_w: w,
                    img_h: h,
                    drag_start: None,
                    drag_current: None,
                });
                ctx.send_viewport_cmd(egui::ViewportCommand::Decorations(false));
                ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(true));
            }
            Err(err) => {
                self.set_status(format!("Bereichsauswahl fehlgeschlagen: {err}"), true);
            }
        }
    }

    fn close_region_picker(&mut self, ctx: &egui::Context) {
        self.region_picker = None;
        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::Decorations(true));
    }

    fn render_region_picker(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.close_region_picker(ctx);
            self.set_status("Bereichsauswahl abgebrochen.", false);
            return;
        }

        let mut finish_rect: Option<RegionRect> = None;
        let mut cancel = false;

        egui::CentralPanel::default()
            .frame(Frame::NONE)
            .show(ctx, |ui| {
                let full_rect = ui.max_rect();
                let resp = ui.allocate_rect(full_rect, Sense::click_and_drag());
                ctx.set_cursor_icon(egui::CursorIcon::Crosshair);

                let Some(picker) = self.region_picker.as_mut() else {
                    return;
                };

                // Hintergrund-Standbild des Monitors
                let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
                ui.painter()
                    .image(picker.texture.id(), full_rect, uv, Color32::WHITE);

                if resp.drag_started() {
                    if let Some(pos) = resp.interact_pointer_pos() {
                        picker.drag_start = Some(pos);
                        picker.drag_current = Some(pos);
                    }
                }
                if resp.dragged() {
                    if let Some(pos) = resp.interact_pointer_pos() {
                        picker.drag_current = Some(pos);
                    }
                }

                let dim = Color32::from_black_alpha(125);
                if let (Some(a), Some(b)) = (picker.drag_start, picker.drag_current) {
                    let sel = egui::Rect::from_two_pos(a, b).intersect(full_rect);

                    // 4 abgedunkelte Bereiche rund um das ausgewählte Rechteck
                    let top = egui::Rect::from_min_max(
                        full_rect.min,
                        egui::pos2(full_rect.max.x, sel.min.y),
                    );
                    let bottom = egui::Rect::from_min_max(
                        egui::pos2(full_rect.min.x, sel.max.y),
                        full_rect.max,
                    );
                    let left = egui::Rect::from_min_max(
                        egui::pos2(full_rect.min.x, sel.min.y),
                        egui::pos2(sel.min.x, sel.max.y),
                    );
                    let right = egui::Rect::from_min_max(
                        egui::pos2(sel.max.x, sel.min.y),
                        egui::pos2(full_rect.max.x, sel.max.y),
                    );
                    for r in [top, bottom, left, right] {
                        if r.width() > 0.0 && r.height() > 0.0 {
                            ui.painter().rect_filled(r, CornerRadius::ZERO, dim);
                        }
                    }

                    // Bandicam-roter Rahmen + blaue Eck-Griffe
                    ui.painter().rect_stroke(
                        sel,
                        CornerRadius::ZERO,
                        Stroke::new(2.0_f32, REC_RED),
                        egui::StrokeKind::Outside,
                    );
                    let handle = 6.0_f32;
                    for corner in [sel.left_top(), sel.right_top(), sel.left_bottom(), sel.right_bottom()] {
                        let hr = egui::Rect::from_center_size(corner, Vec2::splat(handle));
                        ui.painter()
                            .rect_filled(hr, CornerRadius::same(1), ACCENT_BLUE);
                    }

                    // Physische Pixelmaße live berechnen & anzeigen
                    let sx = picker.img_w as f32 / full_rect.width().max(1.0);
                    let sy = picker.img_h as f32 / full_rect.height().max(1.0);
                    let px_x = ((sel.min.x - full_rect.min.x) * sx).round().max(0.0) as u32;
                    let px_y = ((sel.min.y - full_rect.min.y) * sy).round().max(0.0) as u32;
                    let px_w = (sel.width() * sx).round().max(0.0) as u32;
                    let px_h = (sel.height() * sy).round().max(0.0) as u32;

                    let badge_text = format!("{px_w} × {px_h}  ({px_x}, {px_y})");
                    let badge_pos = egui::pos2(
                        sel.min.x.clamp(full_rect.min.x + 8.0, full_rect.max.x - 190.0),
                        (sel.min.y - 26.0).max(full_rect.min.y + 44.0),
                    );
                    let badge_rect =
                        egui::Rect::from_min_size(badge_pos, Vec2::new(182.0, 22.0));
                    ui.painter().rect_filled(
                        badge_rect,
                        CornerRadius::same(3),
                        Color32::from_rgba_unmultiplied(20, 24, 30, 230),
                    );
                    ui.painter().text(
                        badge_rect.center(),
                        Align2::CENTER_CENTER,
                        badge_text,
                        FontId::proportional(12.5),
                        Color32::WHITE,
                    );

                    if resp.drag_stopped() {
                        if px_w >= 16 && px_h >= 16 {
                            finish_rect = Some(RegionRect {
                                x: px_x,
                                y: px_y,
                                width: px_w,
                                height: px_h,
                            });
                        } else {
                            cancel = true;
                        }
                    }
                } else {
                    ui.painter().rect_filled(full_rect, CornerRadius::ZERO, dim);
                }

                // Hinweis-Banner oben in der Mitte
                let hint_rect = egui::Rect::from_center_size(
                    egui::pos2(full_rect.center().x, full_rect.min.y + 24.0),
                    Vec2::new(500.0, 30.0),
                );
                ui.painter().rect_filled(
                    hint_rect,
                    CornerRadius::same(4),
                    Color32::from_rgba_unmultiplied(24, 28, 34, 235),
                );
                ui.painter().rect_stroke(
                    hint_rect,
                    CornerRadius::same(4),
                    Stroke::new(1.0_f32, ACCENT_BLUE),
                    egui::StrokeKind::Inside,
                );
                ui.painter().text(
                    hint_rect.center(),
                    Align2::CENTER_CENTER,
                    "Aufnahmebereich mit der Maus aufziehen • Loslassen zum Übernehmen • ESC = Abbruch",
                    FontId::proportional(12.5),
                    TEXT_PRIMARY,
                );
            });

        if let Some(reg) = finish_rect {
            self.region = reg;
            self.capture_mode = CaptureMode::ScreenRegion(reg);
            self.close_region_picker(ctx);
            self.set_status(
                format!(
                    "Aufnahmebereich markiert: {}×{} bei ({}, {})",
                    reg.width, reg.height, reg.x, reg.y
                ),
                false,
            );
        } else if cancel {
            self.close_region_picker(ctx);
            self.set_status("Auswahl zu klein – bitte Bereich größer aufziehen.", true);
        }
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        if ctx.wants_keyboard_input() {
            return;
        }
        let (f12, f11, f9) = ctx.input(|i| {
            (
                i.key_pressed(Key::F12),
                i.key_pressed(Key::F11),
                i.key_pressed(Key::F9),
            )
        });
        if f12 {
            self.toggle_recording();
        } else if f11 {
            self.capture_screenshot();
        } else if f9 {
            self.toggle_session_pause();
        }
    }

    fn render_header_bar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("header_bar")
            .frame(
                Frame::default()
                    .fill(BG_HEADER)
                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                    .inner_margin(Margin::symmetric(14, 7)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let (emblem_rect, _) =
                        ui.allocate_exact_size(Vec2::new(22.0, 22.0), Sense::hover());
                    draw_brand_emblem(ui.painter(), emblem_rect.center(), ACCENT_BLUE, REC_RED);
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        ui.label(
                            RichText::new("Screen")
                                .size(16.0)
                                .strong()
                                .color(TEXT_PRIMARY),
                        );
                        ui.label(
                            RichText::new("craft")
                                .size(16.0)
                                .strong()
                                .color(ACCENT_BLUE),
                        );
                    });

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add(egui::Button::new(RichText::new("?").color(TEXT_MUTED)).frame(false))
                            .on_hover_text("Über Screencraft / About")
                            .clicked()
                        {
                            self.page = SidebarPage::Ueber;
                        }
                        let lang_btn = ui
                            .add(
                                egui::Button::new(
                                    RichText::new(self.lang.code())
                                        .size(11.0)
                                        .strong()
                                        .color(TEXT_MUTED),
                                )
                                .frame(false),
                            )
                            .on_hover_text("Sprache / Language wechseln");
                        let lang_popup = ui.make_persistent_id("lang_header_popup");
                        if lang_btn.clicked() {
                            ui.memory_mut(|m| m.toggle_popup(lang_popup));
                        }
                        egui::popup_below_widget(
                            ui,
                            lang_popup,
                            &lang_btn,
                            egui::PopupCloseBehavior::CloseOnClick,
                            |ui| {
                                ui.set_min_width(110.0);
                                for l in Language::ALL {
                                    if ui.selectable_label(self.lang == l, l.name()).clicked() {
                                        self.lang = l;
                                        self.set_status(strings(l).footer_tip, false);
                                    }
                                }
                            },
                        );
                        let timer_col = if self.auto_stop_enabled {
                            ACCENT_BLUE
                        } else {
                            TEXT_MUTED
                        };
                        if ui
                            .add(
                                egui::Button::new(RichText::new("🕒").color(timer_col)).frame(false),
                            )
                            .on_hover_text("Aufnahme-Timer / Auto-Stopp")
                            .clicked()
                        {
                            self.show_timer_modal = !self.show_timer_modal;
                        }
                        if ui
                            .add(
                                egui::Button::new(RichText::new("📁").color(TEXT_MUTED))
                                    .frame(false),
                            )
                            .on_hover_text("Ausgabeordner öffnen")
                            .clicked()
                        {
                            self.open_output_dir();
                        }
                        if ui
                            .add(
                                egui::Button::new(RichText::new("↻").color(TEXT_MUTED))
                                    .frame(false),
                            )
                            .on_hover_text("Monitore & Geräte aktualisieren")
                            .clicked()
                        {
                            self.refresh_devices();
                            self.refresh_entries();
                            self.set_status(
                                "Monitore, Audio/Video-Geräte und Liste aktualisiert.",
                                false,
                            );
                        }
                    });
                });
            });
    }

    fn render_action_toolbar(&mut self, ctx: &egui::Context) {
        let is_recording = self.is_recording();
        let is_paused = self.is_paused();
        let supports_pause = self.supports_pause();
        let elapsed = self.session_elapsed();

        let mic_level = self.audio_monitor.mic_level();
        let speaker_level = self.audio_monitor.speaker_level();

        egui::TopBottomPanel::top("action_toolbar")
            .frame(
                Frame::default()
                    .fill(BG_TOOLBAR)
                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                    .inner_margin(Margin::symmetric(12, 8)),
            )
            .show(ctx, |ui| {
                ui.set_height(52.0);
                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;

                    // === 1) Moderne abgerundete Modus-Leiste (Bildschirm + v | Gerät | Spiel) ===
                    let screen_active = matches!(
                        self.capture_mode,
                        CaptureMode::ScreenFullscreen | CaptureMode::ScreenRegion(_)
                    );

                    ui.add_enabled_ui(!is_recording, |ui| {
                        Frame::default()
                            .fill(Color32::from_rgb(16, 19, 25))
                            .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                            .corner_radius(CornerRadius::same(10))
                            .inner_margin(Margin::same(3))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 3.0;

                                    // Monitor-Pill + Dropdown-Pfeil
                                    let (mon_rect, mon_resp) = ui.allocate_exact_size(
                                        Vec2::new(50.0, 42.0),
                                        Sense::click(),
                                    );
                                    let mon_bg = if screen_active {
                                        ACCENT_BLUE
                                    } else if mon_resp.hovered() {
                                        BG_TILE_HOVER
                                    } else {
                                        BG_TILE
                                    };
                                    ui.painter().rect_filled(
                                        mon_rect,
                                        CornerRadius {
                                            nw: 7,
                                            sw: 7,
                                            ne: 2,
                                            se: 2,
                                        },
                                        mon_bg,
                                    );
                                    draw_monitor_icon(
                                        ui.painter(),
                                        mon_rect.center(),
                                        if screen_active {
                                            Color32::from_rgb(12, 18, 22)
                                        } else {
                                            ICON_LIGHT
                                        },
                                    );
                                    if mon_resp
                                        .on_hover_text("Bildschirmaufnahme (Vollbild)")
                                        .clicked()
                                    {
                                        self.capture_mode = CaptureMode::ScreenFullscreen;
                                        self.set_status("Modus: Vollbild-Bildschirmaufnahme", false);
                                    }

                                    let (drop_rect, drop_resp) = ui.allocate_exact_size(
                                        Vec2::new(18.0, 42.0),
                                        Sense::click(),
                                    );
                                    let drop_bg = if screen_active {
                                        if drop_resp.hovered() {
                                            ACCENT_BLUE_DARK
                                        } else {
                                            ACCENT_BLUE
                                        }
                                    } else if drop_resp.hovered() {
                                        BG_TILE_HOVER
                                    } else {
                                        BG_TILE
                                    };
                                    ui.painter().rect_filled(
                                        drop_rect,
                                        CornerRadius {
                                            nw: 2,
                                            sw: 2,
                                            ne: 7,
                                            se: 7,
                                        },
                                        drop_bg,
                                    );
                                    draw_chevron(
                                        ui.painter(),
                                        drop_rect.center(),
                                        false,
                                        3.8,
                                        if screen_active {
                                            Color32::from_rgb(12, 18, 22)
                                        } else {
                                            ICON_LIGHT
                                        },
                                    );
                                    let drop_resp = drop_resp.on_hover_text(
                                        "Bildschirm, Alle Bildschirme oder Bereich wählen",
                                    );
                                    let screen_popup_id =
                                        ui.make_persistent_id("screen_mode_popup");
                                    if drop_resp.clicked() {
                                        ui.memory_mut(|m| m.toggle_popup(screen_popup_id));
                                    }
                                    let mut launch_picker = false;
                                    egui::popup_below_widget(
                                        ui,
                                        screen_popup_id,
                                        &drop_resp,
                                        egui::PopupCloseBehavior::CloseOnClick,
                                        |ui| {
                                            ui.set_min_width(245.0);
                                            for m in &self.monitors {
                                                let active = self.monitor_target
                                                    == MonitorTarget::Single(m.index)
                                                    && self.capture_mode
                                                        == CaptureMode::ScreenFullscreen;
                                                if ui
                                                    .selectable_label(
                                                        active,
                                                        format!(
                                                            "Bildschirm {} ({}×{})",
                                                            m.index + 1,
                                                            m.width,
                                                            m.height
                                                        ),
                                                    )
                                                    .clicked()
                                                {
                                                    self.monitor_target =
                                                        MonitorTarget::Single(m.index);
                                                    self.capture_mode =
                                                        CaptureMode::ScreenFullscreen;
                                                }
                                            }
                                            if self.monitors.len() > 1 {
                                                let (_, _, aw, ah) =
                                                    combined_monitors_bounds(&self.monitors);
                                                let all_active = self.monitor_target
                                                    == MonitorTarget::All
                                                    && self.capture_mode
                                                        == CaptureMode::ScreenFullscreen;
                                                if ui
                                                    .selectable_label(
                                                        all_active,
                                                        format!("Alle Bildschirme ({aw}×{ah})"),
                                                    )
                                                    .clicked()
                                                {
                                                    self.monitor_target = MonitorTarget::All;
                                                    self.capture_mode =
                                                        CaptureMode::ScreenFullscreen;
                                                }
                                            }
                                            ui.separator();
                                            if ui.button("Bereich mit Maus markieren").clicked() {
                                                launch_picker = true;
                                            }
                                            if ui.button("Bereich manuell eingeben...").clicked() {
                                                self.capture_mode =
                                                    CaptureMode::ScreenRegion(self.region);
                                                self.show_region_modal = true;
                                            }
                                            ui.separator();
                                            ui.checkbox(
                                                &mut self.show_red_border,
                                                "Aufnahmerahmen anzeigen",
                                            );
                                        },
                                    );
                                    if launch_picker {
                                        self.start_region_picker(ctx);
                                    }

                                    ui.add_space(2.0);

                                    // 2) HDMI / Gerät-Pill
                                    let dev_active = self.capture_mode == CaptureMode::Device;
                                    let (dev_rect, dev_resp) = ui.allocate_exact_size(
                                        Vec2::new(56.0, 42.0),
                                        Sense::click(),
                                    );
                                    let dev_bg = if dev_active {
                                        ACCENT_BLUE
                                    } else if dev_resp.hovered() {
                                        BG_TILE_HOVER
                                    } else {
                                        BG_TILE
                                    };
                                    ui.painter().rect_filled(
                                        dev_rect,
                                        CornerRadius::same(7),
                                        dev_bg,
                                    );
                                    draw_hdmi_icon(
                                        ui.painter(),
                                        dev_rect.center(),
                                        if dev_active {
                                            Color32::from_rgb(12, 18, 22)
                                        } else {
                                            ICON_LIGHT
                                        },
                                        dev_bg,
                                    );
                                    if dev_resp
                                        .on_hover_text(
                                            "Geräteaufnahme (Webcam / HDMI-Capture direkt)",
                                        )
                                        .clicked()
                                    {
                                        self.capture_mode = CaptureMode::Device;
                                        if let Some(dev) = self.active_video_device() {
                                            self.set_status(
                                                format!("Gerätemodus aktiv: {dev}"),
                                                false,
                                            );
                                        } else {
                                            self.set_status(
                                                "Kein Video-/HDMI-Gerät erkannt (prüfe ↻).",
                                                true,
                                            );
                                        }
                                    }

                                    // 3) Spiel-Preset-Pill
                                    let game_active = self.capture_mode == CaptureMode::GamePreset;
                                    let (game_rect, game_resp) = ui.allocate_exact_size(
                                        Vec2::new(56.0, 42.0),
                                        Sense::click(),
                                    );
                                    let game_bg = if game_active {
                                        ACCENT_BLUE
                                    } else if game_resp.hovered() {
                                        BG_TILE_HOVER
                                    } else {
                                        BG_TILE
                                    };
                                    ui.painter().rect_filled(
                                        game_rect,
                                        CornerRadius::same(7),
                                        game_bg,
                                    );
                                    draw_gamepad_icon(
                                        ui.painter(),
                                        game_rect.center(),
                                        if game_active {
                                            Color32::from_rgb(12, 18, 22)
                                        } else {
                                            ICON_LIGHT
                                        },
                                        game_bg,
                                    );
                                    if game_resp
                                        .on_hover_text("Spiel-Preset (60 FPS Vollbild-Aufnahme)")
                                        .clicked()
                                    {
                                        self.capture_mode = CaptureMode::GamePreset;
                                        self.fps = 60;
                                        self.set_status(
                                            "Spiel-Preset aktiviert (60 FPS).",
                                            false,
                                        );
                                    }
                                });
                            });
                    });

                    ui.add_space(6.0);

                    // === 2) Medien- & Overlay-Steuerung (Webcam | Lautsprecher | Mikrofon | Maus | T) ===
                    ui.add_enabled_ui(!is_recording, |ui| {
                        // Abgerundete Webcam-PiP-Pill
                        let has_cam = self.active_video_device().is_some();
                        let cam_active = self.webcam_pip_enabled && has_cam;
                        let (cam_rect, cam_resp) =
                            ui.allocate_exact_size(Vec2::new(52.0, 44.0), Sense::click());
                        let cam_bg = if cam_active {
                            Color32::from_rgba_unmultiplied(20, 184, 166, 46)
                        } else if cam_resp.hovered() {
                            BG_TILE_HOVER
                        } else {
                            Color32::from_rgb(20, 24, 32)
                        };
                        ui.painter()
                            .rect_filled(cam_rect, CornerRadius::same(8), cam_bg);
                        ui.painter().rect_stroke(
                            cam_rect,
                            CornerRadius::same(8),
                            Stroke::new(
                                1.0_f32,
                                if cam_active {
                                    ACCENT_BLUE
                                } else {
                                    BORDER_SUBTLE
                                },
                            ),
                            egui::StrokeKind::Inside,
                        );
                        draw_webcam_icon(
                            ui.painter(),
                            cam_rect.center(),
                            if cam_active { ACCENT_BLUE } else { ICON_DIM },
                            cam_bg,
                            !cam_active,
                            ICON_LIGHT,
                        );
                        let cam_resp = cam_resp.on_hover_text(
                            "Webcam-Overlay (Bild-im-Bild) ein/aus • Rechtsklick für Einstellungen",
                        );
                        if cam_resp.clicked() {
                            if !has_cam {
                                self.set_status("Keine Webcam erkannt (prüfe ↻).", true);
                            } else {
                                self.webcam_pip_enabled = !self.webcam_pip_enabled;
                                self.set_status(
                                    if self.webcam_pip_enabled {
                                        format!(
                                            "Webcam-Overlay aktiv ({}, {}%).",
                                            self.webcam_corner.label(),
                                            self.webcam_size_pct
                                        )
                                    } else {
                                        "Webcam-Overlay deaktiviert.".into()
                                    },
                                    false,
                                );
                            }
                        }
                        if cam_resp.secondary_clicked() {
                            self.settings_tab = SettingsTab::Webcam;
                            self.show_record_settings = true;
                        }

                        ui.add_space(10.0);

                        // Lautsprecher + Live-Blau-Balken + Bandicam-Dropdown-Menü
                        let speaker_popup_id = ui.make_persistent_id("speaker_device_popup");
                        let mut speaker_drop_resp: Option<egui::Response> = None;
                        ui.vertical(|ui| {
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 5.0;
                                let (sp_rect, sp_resp) =
                                    ui.allocate_exact_size(Vec2::new(26.0, 32.0), Sense::click());
                                let sp_col = if !self.speaker_enabled {
                                    ICON_DIM
                                } else if sp_resp.hovered() {
                                    Color32::WHITE
                                } else {
                                    ICON_LIGHT
                                };
                                draw_speaker_icon(ui.painter(), sp_rect.center(), sp_col);
                                if sp_resp
                                    .on_hover_text(
                                        "Lautsprecher ein/aus (Klick) • Pfeil unten für Ausgabegerät & Lautstärke",
                                    )
                                    .clicked()
                                {
                                    self.speaker_enabled = !self.speaker_enabled;
                                    let sp_name = self
                                        .selected_speaker
                                        .and_then(|i| self.output_devices.get(i))
                                        .cloned();
                                    self.audio_monitor
                                        .switch_speaker(sp_name.as_deref(), self.speaker_enabled);
                                }
                                draw_vertical_vu_meter(
                                    ui,
                                    if self.speaker_enabled {
                                        speaker_level * (self.speaker_volume_pct as f32 / 100.0)
                                    } else {
                                        0.0
                                    },
                                    false,
                                );
                            });
                            let (sp_arr_rect, sp_arr_resp) =
                                ui.allocate_exact_size(Vec2::new(34.0, 12.0), Sense::click());
                            draw_chevron(
                                ui.painter(),
                                sp_arr_rect.center(),
                                false,
                                3.5,
                                if sp_arr_resp.hovered() {
                                    Color32::WHITE
                                } else {
                                    ICON_DIM
                                },
                            );
                            let sp_arr_resp =
                                sp_arr_resp.on_hover_text("Lautsprecher & Ausgabegerät wählen");
                            if sp_arr_resp.clicked() {
                                ui.memory_mut(|m| m.toggle_popup(speaker_popup_id));
                            }
                            speaker_drop_resp = Some(sp_arr_resp);
                        });

                        if let Some(ref resp) = speaker_drop_resp {
                            let mut speaker_action: Option<Option<Option<usize>>> = None; // Some(None)=off, Some(Some(None))=default, Some(Some(Some(i)))=device i
                            let mut open_advanced = false;
                            egui::popup_below_widget(
                                ui,
                                speaker_popup_id,
                                resp,
                                egui::PopupCloseBehavior::CloseOnClickOutside,
                                |ui| {
                                    ui.set_min_width(336.0);
                                    ui.set_max_width(356.0);
                                    ui.spacing_mut().item_spacing.y = 4.0;

                                    draw_popup_volume_card(
                                        ui,
                                        false,
                                        self.speaker_enabled,
                                        &mut self.speaker_volume_pct,
                                        speaker_level,
                                        ACCENT_BLUE,
                                    );

                                    ui.add_space(4.0);
                                    draw_popup_section_header(ui, "AUSGABEGERÄT (SYSTEMTON)");

                                    if draw_popup_device_row(
                                        ui,
                                        "sp_row_default",
                                        "Standard-Ausgabegerät",
                                        Some("Folgt der Windows-Standardausgabe"),
                                        self.speaker_enabled && self.selected_speaker.is_none(),
                                        ACCENT_BLUE,
                                    ) {
                                        speaker_action = Some(Some(None));
                                        ui.memory_mut(|m| m.close_popup());
                                    }

                                    for (i, dev) in self.output_devices.iter().enumerate() {
                                        let (title, sub) = split_device_name(dev);
                                        if draw_popup_device_row(
                                            ui,
                                            ("sp_row_dev", i),
                                            title,
                                            sub,
                                            self.speaker_enabled && self.selected_speaker == Some(i),
                                            ACCENT_BLUE,
                                        ) {
                                            speaker_action = Some(Some(Some(i)));
                                            ui.memory_mut(|m| m.close_popup());
                                        }
                                    }

                                    draw_popup_divider(ui);

                                    if draw_popup_action_row(
                                        ui,
                                        "sp_row_off",
                                        true,
                                        "Lautsprecher ausschalten",
                                        !self.speaker_enabled,
                                        REC_RED,
                                    ) {
                                        speaker_action = Some(None);
                                        ui.memory_mut(|m| m.close_popup());
                                    }
                                    if draw_popup_action_row(
                                        ui,
                                        "sp_row_adv",
                                        false,
                                        "Erweiterte Audio-Einstellungen...",
                                        false,
                                        ACCENT_BLUE,
                                    ) {
                                        open_advanced = true;
                                        ui.memory_mut(|m| m.close_popup());
                                    }
                                },
                            );
                            if let Some(act) = speaker_action {
                                match act {
                                    None => {
                                        self.speaker_enabled = false;
                                        self.audio_monitor.switch_speaker(None, false);
                                        self.set_status("Lautsprecher ausgeschaltet.", false);
                                    }
                                    Some(None) => {
                                        self.speaker_enabled = true;
                                        self.selected_speaker = None;
                                        self.audio_monitor.switch_speaker(None, true);
                                        self.set_status(
                                            "Lautsprecher: Standard-Ausgabegerät",
                                            false,
                                        );
                                    }
                                    Some(Some(idx)) => {
                                        self.speaker_enabled = true;
                                        self.selected_speaker = Some(idx);
                                        let name = self.output_devices.get(idx).cloned();
                                        self.audio_monitor
                                            .switch_speaker(name.as_deref(), true);
                                        if let Some(n) = name {
                                            self.set_status(format!("Lautsprecher: {n}"), false);
                                        }
                                    }
                                }
                            }
                            if open_advanced {
                                self.settings_tab = SettingsTab::Ton;
                                self.show_record_settings = true;
                            }
                        }

                        ui.add_space(8.0);

                        // Mikrofon + Live-Orange-Balken + Bandicam-Dropdown-Menü
                        let mic_popup_id = ui.make_persistent_id("mic_device_popup");
                        let mut mic_drop_resp: Option<egui::Response> = None;
                        ui.vertical(|ui| {
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 5.0;
                                let (mic_rect, mic_resp) =
                                    ui.allocate_exact_size(Vec2::new(24.0, 32.0), Sense::click());
                                let mic_col = if self.mic_enabled {
                                    if mic_level > 0.08 {
                                        Color32::WHITE
                                    } else {
                                        ICON_LIGHT
                                    }
                                } else {
                                    ICON_DIM
                                };
                                draw_mic_icon(ui.painter(), mic_rect.center(), mic_col);
                                let mic_tip = self
                                    .selected_mic_name()
                                    .map(|m| format!("Mikrofon ({m}) – Klicken zum Ein-/Ausschalten"))
                                    .unwrap_or_else(|| "Kein Mikrofon erkannt".into());
                                if mic_resp.on_hover_text(mic_tip).clicked() {
                                    if self.dshow.audio_devices.is_empty() {
                                        self.set_status("Kein Mikrofon erkannt.", true);
                                    } else {
                                        self.mic_enabled = !self.mic_enabled;
                                        self.set_status(
                                            if self.mic_enabled {
                                                "Mikrofon-Aufnahme aktiviert."
                                            } else {
                                                "Mikrofon-Aufnahme deaktiviert."
                                            },
                                            false,
                                        );
                                    }
                                }
                                draw_vertical_vu_meter(
                                    ui,
                                    if self.mic_enabled {
                                        mic_level * (self.mic_volume_pct as f32 / 100.0)
                                    } else {
                                        0.0
                                    },
                                    true,
                                );
                            });
                            let (md_rect, drop_btn) =
                                ui.allocate_exact_size(Vec2::new(34.0, 12.0), Sense::click());
                            draw_chevron(
                                ui.painter(),
                                md_rect.center(),
                                false,
                                3.5,
                                if drop_btn.hovered() {
                                    Color32::WHITE
                                } else {
                                    ICON_DIM
                                },
                            );
                            let drop_btn = drop_btn.on_hover_text("Mikrofon & Lautstärke wählen");
                            if drop_btn.clicked() {
                                ui.memory_mut(|m| m.toggle_popup(mic_popup_id));
                            }
                            mic_drop_resp = Some(drop_btn);
                        });

                        if let Some(ref resp) = mic_drop_resp {
                            let mut changed_mic: Option<Option<usize>> = None;
                            let mut open_advanced = false;
                            egui::popup_below_widget(
                                ui,
                                mic_popup_id,
                                resp,
                                egui::PopupCloseBehavior::CloseOnClickOutside,
                                |ui| {
                                    ui.set_min_width(336.0);
                                    ui.set_max_width(356.0);
                                    ui.spacing_mut().item_spacing.y = 4.0;

                                    draw_popup_volume_card(
                                        ui,
                                        true,
                                        self.mic_enabled,
                                        &mut self.mic_volume_pct,
                                        mic_level,
                                        PAUSE_AMBER,
                                    );

                                    ui.add_space(4.0);
                                    draw_popup_section_header(ui, "MIKROFON (EINGABEGERÄT)");

                                    if self.dshow.audio_devices.is_empty() {
                                        Frame::default()
                                            .fill(Color32::from_rgb(26, 30, 38))
                                            .corner_radius(CornerRadius::same(6))
                                            .inner_margin(Margin::same(10))
                                            .show(ui, |ui| {
                                                ui.set_min_width(ui.available_width());
                                                ui.label(
                                                    RichText::new("Keine Mikrofone erkannt.")
                                                        .color(STATUS_ERR)
                                                        .size(12.5),
                                                );
                                            });
                                    } else {
                                        for (i, dev) in self.dshow.audio_devices.iter().enumerate() {
                                            let (title, sub) = split_device_name(dev);
                                            if draw_popup_device_row(
                                                ui,
                                                ("mic_row_dev", i),
                                                title,
                                                sub,
                                                self.mic_enabled && self.selected_audio == Some(i),
                                                PAUSE_AMBER,
                                            ) {
                                                changed_mic = Some(Some(i));
                                                ui.memory_mut(|m| m.close_popup());
                                            }
                                        }
                                    }

                                    draw_popup_divider(ui);

                                    if draw_popup_action_row(
                                        ui,
                                        "mic_row_off",
                                        true,
                                        "Mikrofon ausschalten",
                                        !self.mic_enabled,
                                        REC_RED,
                                    ) {
                                        changed_mic = Some(None);
                                        ui.memory_mut(|m| m.close_popup());
                                    }
                                    if draw_popup_action_row(
                                        ui,
                                        "mic_row_adv",
                                        false,
                                        "Erweiterte Audio-Einstellungen...",
                                        false,
                                        ACCENT_BLUE,
                                    ) {
                                        open_advanced = true;
                                        ui.memory_mut(|m| m.close_popup());
                                    }
                                },
                            );
                            if let Some(choice) = changed_mic {
                                match choice {
                                    Some(idx) => {
                                        self.selected_audio = Some(idx);
                                        self.mic_enabled = true;
                                        let name = self.selected_mic_name();
                                        self.audio_monitor.switch_mic(name.as_deref());
                                        if let Some(n) = name {
                                            self.set_status(format!("Mikrofon gewählt: {n}"), false);
                                        }
                                    }
                                    None => {
                                        self.mic_enabled = false;
                                        self.set_status("Mikrofon ausgeschaltet.", false);
                                    }
                                }
                            }
                            if open_advanced {
                                self.settings_tab = SettingsTab::Ton;
                                self.show_record_settings = true;
                            }
                        }

                        ui.add_space(6.0);

                        // Mausklick-Icon -> öffnet Aufnahme Einstellungen (Tab: Maus)
                        let (mouse_rect, mouse_resp) =
                            ui.allocate_exact_size(Vec2::new(34.0, 44.0), Sense::click());
                        draw_mouse_click_icon(
                            ui.painter(),
                            mouse_rect.center(),
                            if self.mouse_click_effects || self.mouse_highlight {
                                ACCENT_BLUE
                            } else if mouse_resp.hovered() {
                                ICON_LIGHT
                            } else {
                                ICON_DIM
                            },
                        );
                        if mouse_resp
                            .on_hover_text("Maus-Effekte & Aufnahme-Einstellungen öffnen")
                            .clicked()
                        {
                            self.settings_tab = SettingsTab::Maus;
                            self.show_record_settings = true;
                        }

                        // Vertikale Trennlinie
                        let (div1, _) =
                            ui.allocate_exact_size(Vec2::new(8.0, 28.0), Sense::hover());
                        ui.painter().line_segment(
                            [
                                egui::pos2(div1.center().x, div1.top()),
                                egui::pos2(div1.center().x, div1.bottom()),
                            ],
                            Stroke::new(1.0_f32, BORDER_SUBTLE),
                        );

                        // Text-Overlay Serif-T
                        let (t_rect, t_resp) =
                            ui.allocate_exact_size(Vec2::new(34.0, 44.0), Sense::click());
                        let t_col = if self.text_overlay_enabled {
                            ACCENT_BLUE
                        } else if t_resp.hovered() {
                            ICON_LIGHT
                        } else {
                            ICON_DIM
                        };
                        draw_text_t_icon(ui.painter(), t_rect.center(), t_col);
                        if t_resp
                            .on_hover_text("Text-Overlay / Wasserzeichen konfigurieren")
                            .clicked()
                        {
                            self.settings_tab = SettingsTab::Text;
                            self.show_record_settings = true;
                        }

                        // Vertikale Trennlinie
                        let (div2, _) =
                            ui.allocate_exact_size(Vec2::new(8.0, 28.0), Sense::hover());
                        ui.painter().line_segment(
                            [
                                egui::pos2(div2.center().x, div2.top()),
                                egui::pos2(div2.center().x, div2.bottom()),
                            ],
                            Stroke::new(1.0_f32, BORDER_SUBTLE),
                        );
                    });

                    // === 3) Rechte Aufnahme-Steuerung: Pause || | Moderner REC/STOP Capsule-Button | Screenshot ===
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        // Screenshot-Button (abgerundete Kachel)
                        let (cam_shot_rect, shot_resp) =
                            ui.allocate_exact_size(Vec2::new(38.0, 38.0), Sense::click());
                        let shot_bg = if shot_resp.hovered() {
                            BG_TILE_HOVER
                        } else {
                            BG_TILE
                        };
                        ui.painter()
                            .rect_filled(cam_shot_rect, CornerRadius::same(8), shot_bg);
                        ui.painter().rect_stroke(
                            cam_shot_rect,
                            CornerRadius::same(8),
                            Stroke::new(1.0_f32, BORDER_SUBTLE),
                            egui::StrokeKind::Inside,
                        );
                        draw_camera_icon(
                            ui.painter(),
                            cam_shot_rect.center(),
                            if shot_resp.hovered() {
                                Color32::WHITE
                            } else {
                                ICON_LIGHT
                            },
                            shot_bg,
                        );
                        if shot_resp
                            .on_hover_text("Screenshot aufnehmen (F11)")
                            .clicked()
                        {
                            self.capture_screenshot();
                        }

                        ui.add_space(6.0);

                        // Moderner abgerundeter REC / STOP Capsule-Button (Screencraft Signature)
                        let (rec_rect, rec_resp) =
                            ui.allocate_exact_size(Vec2::new(96.0, 40.0), Sense::click());
                        let fill = if is_recording {
                            if rec_resp.hovered() {
                                REC_RED
                            } else {
                                REC_RED_ACTIVE
                            }
                        } else if rec_resp.hovered() {
                            Color32::from_rgb(248, 86, 86)
                        } else {
                            REC_RED
                        };
                        ui.painter()
                            .rect_filled(rec_rect, CornerRadius::same(20), fill);
                        ui.painter().rect_stroke(
                            rec_rect,
                            CornerRadius::same(20),
                            Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 38)),
                            egui::StrokeKind::Inside,
                        );
                        let icon_c = egui::pos2(rec_rect.left() + 24.0, rec_rect.center().y);
                        if is_recording {
                            let sq = egui::Rect::from_center_size(icon_c, Vec2::splat(11.0));
                            ui.painter()
                                .rect_filled(sq, CornerRadius::same(2), Color32::WHITE);
                            ui.painter().text(
                                egui::pos2(rec_rect.left() + 38.0, rec_rect.center().y),
                                Align2::LEFT_CENTER,
                                "STOP",
                                FontId::proportional(14.0),
                                Color32::WHITE,
                            );
                        } else {
                            ui.painter().circle_filled(icon_c, 5.5, Color32::WHITE);
                            ui.painter().text(
                                egui::pos2(rec_rect.left() + 38.0, rec_rect.center().y),
                                Align2::LEFT_CENTER,
                                "REC",
                                FontId::proportional(14.5),
                                Color32::WHITE,
                            );
                        }
                        if rec_resp
                            .on_hover_text(if is_recording {
                                "Aufnahme stoppen (F12)"
                            } else {
                                "Aufnahme starten (F12)"
                            })
                            .clicked()
                        {
                            self.toggle_recording();
                        }

                        ui.add_space(6.0);

                        // Pause || (abgerundete Kachel)
                        let (pause_rect, pause_resp) =
                            ui.allocate_exact_size(Vec2::new(38.0, 38.0), Sense::click());
                        let pause_bg = if is_paused {
                            Color32::from_rgba_unmultiplied(245, 158, 11, 45)
                        } else if is_recording && supports_pause && pause_resp.hovered() {
                            BG_TILE_HOVER
                        } else {
                            BG_TILE
                        };
                        ui.painter()
                            .rect_filled(pause_rect, CornerRadius::same(8), pause_bg);
                        ui.painter().rect_stroke(
                            pause_rect,
                            CornerRadius::same(8),
                            Stroke::new(
                                1.0_f32,
                                if is_paused {
                                    PAUSE_AMBER
                                } else {
                                    BORDER_SUBTLE
                                },
                            ),
                            egui::StrokeKind::Inside,
                        );
                        let pause_col = if is_paused {
                            PAUSE_AMBER
                        } else if is_recording && supports_pause {
                            ICON_LIGHT
                        } else {
                            Color32::from_rgb(76, 84, 98)
                        };
                        draw_pause_icon(ui.painter(), pause_rect.center(), pause_col);
                        let pause_resp = pause_resp.on_hover_text(
                            if is_recording && !supports_pause {
                                "Pause bei aktiver Audio-/Geräteaufnahme deaktiviert"
                            } else {
                                "Aufnahme pausieren / fortsetzen (F9)"
                            },
                        );
                        if is_recording && supports_pause && pause_resp.clicked() {
                            self.toggle_session_pause();
                        }

                        if is_recording {
                            ui.add_space(6.0);
                            let t_col = if is_paused { PAUSE_AMBER } else { REC_RED };
                            ui.label(
                                RichText::new(format_duration(elapsed))
                                    .monospace()
                                    .size(12.5)
                                    .strong()
                                    .color(t_col),
                            );
                        }
                    });
                });
            });
    }

    fn render_monitor_strip(&mut self, ctx: &egui::Context) {
        let is_recording = self.is_recording();
        egui::TopBottomPanel::top("monitor_strip")
            .frame(
                Frame::default()
                    .fill(BG_STRIP)
                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                    .inner_margin(Margin::symmetric(10, 4)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("⛶").size(14.0).color(TEXT_MUTED));

                    let banner = match self.capture_mode {
                        CaptureMode::ScreenRegion(_) => format!(
                            "Bereich: {}×{} - ({}, {}) - {}",
                            self.region.width,
                            self.region.height,
                            self.region.x,
                            self.region.y,
                            match self.monitor_target {
                                MonitorTarget::Single(i) => format!("Bildschirm {}", i + 1),
                                MonitorTarget::All => "Alle Bildschirme".into(),
                            }
                        ),
                        CaptureMode::Device => format!(
                            "Gerät: {}",
                            self.active_video_device()
                                .unwrap_or_else(|| "Keine Kamera".into())
                        ),
                        _ => match self.monitor_target {
                            MonitorTarget::Single(idx) => self
                                .monitors
                                .get(idx)
                                .map(|m| m.banner_text.clone())
                                .unwrap_or_else(|| "Bildschirm 1".into()),
                            MonitorTarget::All => {
                                let (ax, ay, aw, ah) = combined_monitors_bounds(&self.monitors);
                                format!(
                                    "{aw}x{ah} - ({ax}, {ay}) - Alle Bildschirme ({})",
                                    self.monitors.len()
                                )
                            }
                        },
                    };

                    let mut launch_picker = false;
                    ui.add_enabled_ui(!is_recording, |ui| {
                        egui::ComboBox::from_id_salt("monitor_selector")
                            .selected_text(RichText::new(banner).size(12.0).color(TEXT_PRIMARY))
                            .width(370.0)
                            .show_ui(ui, |ui| {
                                for m in &self.monitors {
                                    let sel = self.monitor_target == MonitorTarget::Single(m.index)
                                        && !matches!(
                                            self.capture_mode,
                                            CaptureMode::ScreenRegion(_)
                                        );
                                    if ui.selectable_label(sel, &m.banner_text).clicked() {
                                        self.monitor_target = MonitorTarget::Single(m.index);
                                        if self.capture_mode == CaptureMode::Device
                                            || matches!(
                                                self.capture_mode,
                                                CaptureMode::ScreenRegion(_)
                                            )
                                        {
                                            self.capture_mode = CaptureMode::ScreenFullscreen;
                                        }
                                    }
                                }
                                if self.monitors.len() > 1 {
                                    let (_, _, aw, ah) = combined_monitors_bounds(&self.monitors);
                                    let all_sel = self.monitor_target == MonitorTarget::All
                                        && !matches!(
                                            self.capture_mode,
                                            CaptureMode::ScreenRegion(_)
                                        );
                                    if ui
                                        .selectable_label(
                                            all_sel,
                                            format!(
                                                "{aw}x{ah} - Alle Bildschirme ({})",
                                                self.monitors.len()
                                            ),
                                        )
                                        .clicked()
                                    {
                                        self.monitor_target = MonitorTarget::All;
                                        self.capture_mode = CaptureMode::ScreenFullscreen;
                                    }
                                }
                                ui.separator();
                                if ui.button("Bereich mit Maus markieren").clicked() {
                                    launch_picker = true;
                                }
                                if ui.button("Bereich manuell eingeben...").clicked() {
                                    self.capture_mode = CaptureMode::ScreenRegion(self.region);
                                    self.show_region_modal = true;
                                }
                                ui.separator();
                                ui.checkbox(
                                    &mut self.show_red_border,
                                    "Roten Aufnahmerahmen anzeigen",
                                );
                            });
                    });
                    if launch_picker {
                        self.start_region_picker(ctx);
                    }

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let (chev_rect, chev_resp) =
                            ui.allocate_exact_size(Vec2::new(22.0, 20.0), Sense::click());
                        draw_chevron(
                            ui.painter(),
                            chev_rect.center(),
                            !self.body_collapsed,
                            4.2,
                            if chev_resp.hovered() {
                                TEXT_PRIMARY
                            } else {
                                TEXT_MUTED
                            },
                        );
                        let chev_tip = if self.body_collapsed {
                            "Unteren Bereich wieder ausklappen"
                        } else {
                            "Unteren Bereich einklappen (Kompaktmodus)"
                        };
                        if chev_resp.on_hover_text(chev_tip).clicked() {
                            let cur_rect = ctx.input(|i| i.screen_rect());
                            self.body_collapsed = !self.body_collapsed;
                            if self.body_collapsed {
                                if cur_rect.height() >= 320.0 {
                                    self.expanded_window_height = cur_rect.height();
                                }
                                ctx.send_viewport_cmd(egui::ViewportCommand::MinInnerSize(
                                    Vec2::new(680.0, 152.0),
                                ));
                                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(Vec2::new(
                                    cur_rect.width().max(720.0),
                                    168.0,
                                )));
                            } else {
                                ctx.send_viewport_cmd(egui::ViewportCommand::MinInnerSize(
                                    Vec2::new(720.0, 520.0),
                                ));
                                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(Vec2::new(
                                    cur_rect.width().max(860.0),
                                    self.expanded_window_height.max(580.0),
                                )));
                            }
                        }
                        ui.label(RichText::new("|").color(BORDER_SUBTLE));
                        let (m_rect, m_resp) =
                            ui.allocate_exact_size(Vec2::new(22.0, 20.0), Sense::click());
                        draw_mic_icon(
                            ui.painter(),
                            m_rect.center(),
                            if self.mic_enabled {
                                STATUS_OK
                            } else {
                                TEXT_MUTED
                            },
                        );
                        if m_resp.on_hover_text("Audios & Mikrofon").clicked() {
                            self.page = SidebarPage::Start;
                            self.start_tab = StartTab::Audios;
                            self.refresh_entries();
                        }
                        if ui
                            .add(
                                egui::Button::new(RichText::new("🖼").color(TEXT_MUTED))
                                    .frame(false),
                            )
                            .on_hover_text("Bildeinstellungen")
                            .clicked()
                        {
                            self.page = SidebarPage::Bild;
                        }
                        if ui
                            .add(
                                egui::Button::new(RichText::new("🎬").color(TEXT_MUTED))
                                    .frame(false),
                            )
                            .on_hover_text("Video- & Codec-Einstellungen")
                            .clicked()
                        {
                            self.page = SidebarPage::Video;
                        }
                    });
                });
            });
    }

    fn render_footer_bar(&self, ctx: &egui::Context) {
        egui::TopBottomPanel::bottom("footer_bar")
            .frame(
                Frame::default()
                    .fill(BG_HEADER)
                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                    .inner_margin(Margin::symmetric(12, 6)),
            )
            .show(ctx, |ui| {
                let color = if self.status.is_error {
                    STATUS_ERR
                } else {
                    TEXT_MUTED
                };
                ui.horizontal(|ui| {
                    ui.label(RichText::new("💬").size(12.0).color(color));
                    ui.label(RichText::new(&self.status.text).size(12.0).color(color));
                });
            });
    }

    fn render_sidebar(&mut self, ctx: &egui::Context) {
        egui::SidePanel::left("sidebar")
            .resizable(false)
            .exact_width(182.0)
            .frame(
                Frame::default()
                    .fill(BG_SIDEBAR)
                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                    .inner_margin(Margin::symmetric(10, 12)),
            )
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                let tr = strings(self.lang);
                let nav_items = [
                    (SidebarPage::Start, format!("🏠   {}", tr.nav_start)),
                    (SidebarPage::Allgemein, format!("⚙   {}", tr.nav_general)),
                    (SidebarPage::Video, format!("🎬   {}", tr.nav_video)),
                    (SidebarPage::Bild, format!("🖼   {}", tr.nav_image)),
                    (SidebarPage::Ueber, format!("ℹ   {}", tr.nav_about)),
                ];

                for (target, label) in nav_items {
                    let active = self.page == target;
                    let text_col = if active { Color32::WHITE } else { TEXT_MUTED };

                    let (rect, resp) = ui.allocate_exact_size(
                        Vec2::new(ui.available_width(), 36.0),
                        Sense::click(),
                    );
                    if resp.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    let bg = if active {
                        Color32::from_rgba_unmultiplied(20, 184, 166, 32)
                    } else if resp.hovered() {
                        Color32::from_rgb(35, 42, 54)
                    } else {
                        Color32::TRANSPARENT
                    };
                    ui.painter().rect_filled(rect, CornerRadius::same(7), bg);
                    if active {
                        ui.painter().rect_stroke(
                            rect,
                            CornerRadius::same(7),
                            Stroke::new(
                                1.0_f32,
                                Color32::from_rgba_unmultiplied(20, 184, 166, 95),
                            ),
                            egui::StrokeKind::Inside,
                        );
                        let bar = egui::Rect::from_min_max(
                            egui::pos2(rect.left() + 2.0, rect.top() + 7.0),
                            egui::pos2(rect.left() + 5.0, rect.bottom() - 7.0),
                        );
                        ui.painter()
                            .rect_filled(bar, CornerRadius::same(2), ACCENT_BLUE);
                    }
                    ui.painter().text(
                        egui::pos2(rect.left() + 14.0, rect.center().y),
                        Align2::LEFT_CENTER,
                        &label,
                        FontId::proportional(13.5),
                        text_col,
                    );
                    if resp.clicked() {
                        self.page = target;
                    }
                }

                ui.with_layout(Layout::bottom_up(Align::Center), |ui| {
                    ui.add_space(4.0);
                    let active_cut = self.page == SidebarPage::Schnitt;
                    let cut_btn = egui::Button::new(
                        RichText::new("✂  Videoschnitt")
                            .size(12.5)
                            .strong()
                            .color(if active_cut {
                                Color32::from_rgb(12, 18, 22)
                            } else {
                                TEXT_PRIMARY
                            }),
                    )
                    .fill(if active_cut { ACCENT_BLUE } else { BG_CARD })
                    .stroke(Stroke::new(
                        1.0_f32,
                        if active_cut {
                            ACCENT_BLUE
                        } else {
                            Color32::from_rgba_unmultiplied(20, 184, 166, 110)
                        },
                    ))
                    .min_size(Vec2::new(ui.available_width(), 34.0))
                    .corner_radius(CornerRadius::same(8));

                    if ui
                        .add(cut_btn)
                        .on_hover_text(
                            "Timeline-Videoschnitt, Zensieren (Blur/Pixel) & Tonspur hinzufügen",
                        )
                        .clicked()
                    {
                        self.open_trim_modal(None);
                    }
                });
            });
    }

    fn render_start_page(&mut self, ui: &mut egui::Ui) {
        let tr = strings(self.lang);
        ui.add_space(2.0);
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            let tabs = [
                (StartTab::Aufnahme, tr.tab_capture),
                (StartTab::Videos, tr.tab_videos),
                (StartTab::Bilder, tr.tab_images),
                (StartTab::Audios, tr.tab_audios),
            ];
            for (i, (tab, title)) in tabs.into_iter().enumerate() {
                if i > 0 {
                    ui.add_space(6.0);
                    ui.label(RichText::new("|").color(BORDER_SUBTLE));
                    ui.add_space(6.0);
                }
                let selected = self.start_tab == tab;
                let text = if selected {
                    RichText::new(title)
                        .size(13.5)
                        .strong()
                        .color(Color32::WHITE)
                } else {
                    RichText::new(title).size(13.5).color(TEXT_MUTED)
                };
                if ui.add(egui::Button::new(text).frame(false)).clicked() {
                    self.start_tab = tab;
                    self.selected_entry = None;
                    self.refresh_entries();
                }
            }
        });

        ui.add_space(4.0);
        ui.separator();

        // Pfadzeile exakt wie bei Bandicam
        ui.horizontal(|ui| {
            let path_str = self.output_dir.to_string_lossy().to_string();
            ui.label(RichText::new(path_str).size(12.5).color(TEXT_MUTED));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .add(egui::Button::new(RichText::new("/").color(TEXT_MUTED)).frame(false))
                    .on_hover_text("Ausgabeordner ändern")
                    .clicked()
                {
                    self.choose_output_dir();
                }
                if ui
                    .add(egui::Button::new(RichText::new("📁").color(TEXT_MUTED)).frame(false))
                    .on_hover_text("Ordner im Explorer öffnen")
                    .clicked()
                {
                    self.open_output_dir();
                }
            });
        });

        ui.separator();

        if self.start_tab == StartTab::Aufnahme {
            self.render_live_capture_tab(ui);
        } else {
            self.render_media_list_tab(ui);
        }
    }

    fn render_live_capture_tab(&mut self, ui: &mut egui::Ui) {
        let is_recording = self.is_recording();
        let is_paused = self.is_paused();
        let supports_pause = self.supports_pause();
        let elapsed = self.session_elapsed();
        let mic_level = self.audio_monitor.mic_level();

        Frame::default()
            .fill(BG_CARD)
            .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
            .corner_radius(CornerRadius::same(4))
            .inner_margin(Margin::same(16))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.heading(RichText::new("Live-Aufnahmestatus").color(TEXT_PRIMARY));
                ui.add_space(10.0);

                let monitor_text = match self.monitor_target {
                    MonitorTarget::Single(idx) => self
                        .monitors
                        .get(idx)
                        .map(|m| m.banner_text.clone())
                        .unwrap_or_else(|| "Standard-Bildschirm".into()),
                    MonitorTarget::All => format!("Alle Bildschirme ({})", self.monitors.len()),
                };

                egui::Grid::new("live_status_grid")
                    .num_columns(2)
                    .spacing([18.0, 8.0])
                    .show(ui, |ui| {
                        ui.label(RichText::new("Status:").color(TEXT_MUTED));
                        let (st_text, st_col) = if !is_recording {
                            ("Bereit", STATUS_OK)
                        } else if is_paused {
                            ("Pausiert", PAUSE_AMBER)
                        } else {
                            ("Aufnahme aktiv", REC_RED)
                        };
                        ui.label(RichText::new(st_text).strong().color(st_col));
                        ui.end_row();

                        ui.label(RichText::new("Laufzeit:").color(TEXT_MUTED));
                        ui.label(
                            RichText::new(format_duration(elapsed))
                                .monospace()
                                .strong()
                                .color(TEXT_PRIMARY),
                        );
                        ui.end_row();

                        ui.label(RichText::new("Quelle:").color(TEXT_MUTED));
                        ui.label(RichText::new(monitor_text).color(TEXT_PRIMARY));
                        ui.end_row();

                        ui.label(RichText::new("Webcam-PiP:").color(TEXT_MUTED));
                        let cam_status = if let Some(pip) = self.active_webcam_pip() {
                            format!(
                                "Aktiv ({}, {}, {}%)",
                                pip.device_name,
                                pip.position.label(),
                                pip.width_percent
                            )
                        } else {
                            "Aus".into()
                        };
                        ui.label(RichText::new(cam_status).color(TEXT_PRIMARY));
                        ui.end_row();

                        ui.label(RichText::new("Codec:").color(TEXT_MUTED));
                        ui.label(RichText::new(self.codec.label()).color(TEXT_PRIMARY));
                        ui.end_row();

                        ui.label(RichText::new("Audio:").color(TEXT_MUTED));
                        let audio_desc = match (self.mic_enabled, self.speaker_enabled) {
                            (true, true) => format!(
                                "{} + Systemton",
                                self.selected_mic_name()
                                    .unwrap_or_else(|| "Standard-Mikrofon".into())
                            ),
                            (true, false) => self
                                .selected_mic_name()
                                .unwrap_or_else(|| "Standard-Mikrofon".into()),
                            (false, true) => "Nur Systemton (Lautsprecher)".into(),
                            (false, false) => "Stumm (ohne Audio)".into(),
                        };
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(audio_desc).color(TEXT_PRIMARY));
                            if self.mic_enabled {
                                let bar_w = 90.0;
                                let (rect, _) =
                                    ui.allocate_exact_size(Vec2::new(bar_w, 10.0), Sense::hover());
                                ui.painter().rect_filled(
                                    rect,
                                    CornerRadius::same(2),
                                    Color32::from_rgb(24, 28, 34),
                                );
                                let fill_w = (bar_w * mic_level).max(0.0);
                                if fill_w > 1.0 {
                                    let fill_rect = egui::Rect::from_min_size(
                                        rect.min,
                                        Vec2::new(fill_w, rect.height()),
                                    );
                                    let col = if mic_level > 0.8 {
                                        REC_RED
                                    } else if mic_level > 0.45 {
                                        PAUSE_AMBER
                                    } else {
                                        STATUS_OK
                                    };
                                    ui.painter()
                                        .rect_filled(fill_rect, CornerRadius::same(2), col);
                                }
                            }
                        });
                        ui.end_row();

                        ui.label(RichText::new("Parameter:").color(TEXT_MUTED));
                        ui.label(
                            RichText::new(format!("{} FPS • CRF {}", self.fps, self.crf))
                                .color(TEXT_PRIMARY),
                        );
                        ui.end_row();
                    });

                ui.add_space(16.0);
                ui.horizontal(|ui| {
                    let rec_label = if is_recording {
                        "⏹ Aufnahme stoppen"
                    } else {
                        "⏺ Aufnahme starten"
                    };
                    let rec_fill = if is_recording { REC_RED_ACTIVE } else { REC_RED };
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new(rec_label).strong().color(Color32::WHITE),
                            )
                            .fill(rec_fill)
                            .min_size(Vec2::new(160.0, 34.0)),
                        )
                        .clicked()
                    {
                        self.toggle_recording();
                    }

                    if is_recording && supports_pause {
                        let p_label = if is_paused {
                            "▶ Fortsetzen"
                        } else {
                            "⏸ Pausieren"
                        };
                        if ui
                            .add(
                                egui::Button::new(RichText::new(p_label).color(TEXT_PRIMARY))
                                    .min_size(Vec2::new(120.0, 34.0)),
                            )
                            .clicked()
                        {
                            self.toggle_session_pause();
                        }
                    }

                    if ui
                        .add(
                            egui::Button::new(RichText::new("📷 Screenshot").color(TEXT_PRIMARY))
                                .min_size(Vec2::new(120.0, 34.0)),
                        )
                        .clicked()
                    {
                        self.capture_screenshot();
                    }
                });
            });
    }

    fn render_media_list_tab(&mut self, ui: &mut egui::Ui) {
        let extra_row = if self.start_tab == StartTab::Audios {
            34.0
        } else {
            0.0
        };
        let list_height = (ui.available_height() - 78.0 - extra_row).max(120.0);

        if self.start_tab == StartTab::Audios {
            ui.horizontal(|ui| {
                let is_rec = self.is_recording();
                let btn_text = if is_rec {
                    "■ Audio-Aufnahme stoppen"
                } else {
                    "● Audio-Aufnahme (.m4a) starten"
                };
                if ui
                    .add(
                        egui::Button::new(RichText::new(btn_text).color(Color32::WHITE))
                            .fill(if is_rec { REC_RED_ACTIVE } else { ACCENT_BLUE_DARK }),
                    )
                    .clicked()
                {
                    self.toggle_audio_only_recording();
                }
                if let Some(dev) = self.selected_mic_name() {
                    ui.label(RichText::new(dev).size(11.5).color(TEXT_MUTED));
                }
            });
            ui.add_space(6.0);
        }

        let tr = strings(self.lang);
        ScrollArea::vertical()
            .id_salt("media_list_scroll")
            .max_height(list_height)
            .min_scrolled_height(list_height)
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                if self.entries.is_empty() {
                    ui.add_space(28.0);
                    ui.vertical_centered(|ui| {
                        ui.label(RichText::new(tr.empty_category).color(TEXT_MUTED));
                    });
                    return;
                }

                for idx in 0..self.entries.len() {
                    let selected = self.selected_entry == Some(idx);
                    let name = self.entries[idx].name.clone();
                    let size_text = format_bytes(self.entries[idx].size_bytes);

                    let row_bg = if selected {
                        ACCENT_BLUE_DARK
                    } else {
                        Color32::TRANSPARENT
                    };
                    let (rect, resp) = ui.allocate_exact_size(
                        Vec2::new(ui.available_width(), 25.0),
                        Sense::click(),
                    );
                    let final_bg = if !selected && resp.hovered() {
                        BG_HOVER
                    } else {
                        row_bg
                    };
                    ui.painter()
                        .rect_filled(rect, CornerRadius::same(2), final_bg);

                    ui.painter().text(
                        egui::pos2(rect.left() + 6.0, rect.center().y),
                        Align2::LEFT_CENTER,
                        &name,
                        FontId::proportional(13.0),
                        TEXT_PRIMARY,
                    );
                    ui.painter().text(
                        egui::pos2(rect.right() - 10.0, rect.center().y),
                        Align2::RIGHT_CENTER,
                        &size_text,
                        FontId::proportional(12.5),
                        if selected { Color32::WHITE } else { TEXT_MUTED },
                    );

                    if resp.clicked() {
                        self.selected_entry = Some(idx);
                    }
                    if resp.double_clicked() {
                        let path = self.entries[idx].path.clone();
                        if let Err(err) = opener::open(&path) {
                            self.set_status(format!("Öffnen fehlgeschlagen: {err}"), true);
                        }
                    }
                }
            });

        ui.separator();
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let sort_txt = match self.sort_order {
                SortOrder::Datum => tr.sort_date,
                SortOrder::Name => tr.sort_name,
                SortOrder::Groesse => tr.sort_size,
            };
            if ui
                .add(
                    egui::Button::new(
                        RichText::new(format!("☰ {sort_txt}"))
                            .size(11.5)
                            .color(TEXT_MUTED),
                    )
                    .frame(false),
                )
                .on_hover_text("Sortierreihenfolge wechseln")
                .clicked()
            {
                self.sort_order = self.sort_order.next();
                self.refresh_entries();
            }
        });

        ui.add_space(4.0);
        let has_sel = self.selected_entry_path().is_some();
        let is_video = self
            .selected_entry_path()
            .and_then(|p| {
                p.extension()
                    .and_then(|e| e.to_str())
                    .map(|s| s.to_ascii_lowercase())
            })
            .is_some_and(|e| matches!(e.as_str(), "mp4" | "mkv" | "webm" | "mov" | "avi"));

        ui.columns(4, |cols| {
            if cols[0]
                .add_enabled(
                    has_sel,
                    egui::Button::new(tr.btn_play)
                        .corner_radius(CornerRadius::ZERO)
                        .min_size(Vec2::new(cols[0].available_width(), 30.0)),
                )
                .clicked()
            {
                if let Some(path) = self.selected_entry_path() {
                    if let Err(err) = opener::open(&path) {
                        self.set_status(format!("Öffnen fehlgeschlagen: {err}"), true);
                    }
                }
            }

            if cols[1]
                .add_enabled(
                    has_sel && is_video,
                    egui::Button::new(tr.btn_edit)
                        .corner_radius(CornerRadius::ZERO)
                        .min_size(Vec2::new(cols[1].available_width(), 30.0)),
                )
                .on_hover_text("Verlustfreier Schnitt mit Screencut")
                .clicked()
            {
                self.open_trim_modal(None);
            }

            if cols[2]
                .add(
                    egui::Button::new(tr.btn_open_folder)
                        .corner_radius(CornerRadius::ZERO)
                        .min_size(Vec2::new(cols[2].available_width(), 30.0)),
                )
                .clicked()
            {
                self.open_output_dir();
            }

            if cols[3]
                .add_enabled(
                    has_sel,
                    egui::Button::new(tr.btn_delete)
                        .corner_radius(CornerRadius::ZERO)
                        .min_size(Vec2::new(cols[3].available_width(), 30.0)),
                )
                .clicked()
            {
                if let Some(path) = self.selected_entry_path() {
                    match std::fs::remove_file(&path) {
                        Ok(_) => {
                            self.selected_entry = None;
                            self.refresh_entries();
                            self.set_status("Datei gelöscht.", false);
                        }
                        Err(err) => self.set_status(format!("Löschen fehlgeschlagen: {err}"), true),
                    }
                }
            }
        });
    }

    fn render_general_page(&mut self, ui: &mut egui::Ui) {
        let tr = strings(self.lang);
        ui.heading(RichText::new(tr.general_title).color(TEXT_PRIMARY));
        ui.add_space(10.0);

        Frame::default()
            .fill(BG_CARD)
            .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
            .corner_radius(CornerRadius::same(4))
            .inner_margin(Margin::same(14))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(RichText::new(tr.language_label).strong().color(TEXT_PRIMARY));
                    ui.add_space(10.0);
                    for l in Language::ALL {
                        if ui.selectable_label(self.lang == l, l.name()).clicked() {
                            self.lang = l;
                            self.set_status(strings(l).footer_tip, false);
                        }
                    }
                });
                ui.add_space(6.0);
                ui.checkbox(&mut self.show_red_border, tr.red_border_label);
            });

        ui.add_space(10.0);
        Frame::default()
            .fill(BG_CARD)
            .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
            .corner_radius(CornerRadius::same(4))
            .inner_margin(Margin::same(14))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.label(RichText::new(tr.output_folder).strong().color(TEXT_PRIMARY));
                ui.add_space(4.0);
                ui.label(
                    RichText::new(self.output_dir.to_string_lossy().to_string()).color(TEXT_MUTED),
                );
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button(tr.choose_folder).clicked() {
                        self.choose_output_dir();
                    }
                    if ui.button(tr.open_explorer).clicked() {
                        self.open_output_dir();
                    }
                });
            });

        ui.add_space(10.0);
        Frame::default()
            .fill(BG_CARD)
            .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
            .corner_radius(CornerRadius::same(4))
            .inner_margin(Margin::same(14))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.label(
                    RichText::new("Auto-Stopp Timer & Tastenkürzel")
                        .strong()
                        .color(TEXT_PRIMARY),
                );
                ui.add_space(6.0);
                ui.checkbox(
                    &mut self.auto_stop_enabled,
                    "Aufnahme automatisch stoppen nach Zeitlimit",
                );
                if self.auto_stop_enabled {
                    ui.horizontal(|ui| {
                        ui.label("Dauer (Sekunden):");
                        ui.add(
                            egui::DragValue::new(&mut self.auto_stop_seconds)
                                .speed(5.0)
                                .range(5..=86_400),
                        );
                    });
                }
                ui.add_space(6.0);
                ui.label(
                    RichText::new("Hotkeys (bei aktivem Fenster): F12 = REC/Stop • F9 = Pause • F11 = Screenshot")
                        .size(11.5)
                        .color(TEXT_MUTED),
                );
            });

        ui.add_space(10.0);
        Frame::default()
            .fill(BG_CARD)
            .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
            .corner_radius(CornerRadius::same(4))
            .inner_margin(Margin::same(14))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.label(RichText::new("FFmpeg- & Audio-Status").strong().color(TEXT_PRIMARY));
                ui.add_space(4.0);
                if self.ffmpeg_ok {
                    let loc = self
                        .ffmpeg_info
                        .as_deref()
                        .unwrap_or("verfügbar");
                    draw_status_row(ui, true, &format!("FFmpeg bereit: {loc}"));
                } else {
                    draw_status_row(
                        ui,
                        false,
                        "FFmpeg nicht gefunden. Nutze den aktuellen Screencraft-Installer oder:",
                    );
                    ui.monospace("winget install Gyan.FFmpeg");
                }
                ui.add_space(4.0);
                if self.audio_monitor.mic_ok() {
                    let mic_label = self
                        .selected_mic_name()
                        .unwrap_or_else(|| "Standard-Mikrofon".to_string());
                    draw_status_row(
                        ui,
                        true,
                        &format!("Mikrofon aktiv (WASAPI/CPAL): {mic_label}"),
                    );
                } else {
                    let err_txt = self
                        .audio_monitor
                        .mic_error()
                        .unwrap_or("Kein Mikrofonzugriff");
                    draw_status_row(ui, false, &format!("Mikrofon-Problem: {err_txt}"));
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button("Geräte & FFmpeg neu prüfen").clicked() {
                        self.refresh_devices();
                    }
                    #[cfg(target_os = "windows")]
                    if ui.button("Windows Mikrofon-Datenschutz öffnen").clicked() {
                        let _ = opener::open("ms-settings:privacy-microphone");
                    }
                });
            });
    }

    fn render_video_page(&mut self, ui: &mut egui::Ui) {
        let tr = strings(self.lang);
        let locked = self.is_recording();
        let mic_level = self.audio_monitor.mic_level();
        ui.heading(RichText::new(tr.video_title).color(TEXT_PRIMARY));
        ui.add_space(8.0);

        ScrollArea::vertical().id_salt("video_settings_scroll").show(ui, |ui| {
            ui.add_enabled_ui(!locked, |ui| {
                Frame::default()
                    .fill(BG_CARD)
                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                    .corner_radius(CornerRadius::same(4))
                    .inner_margin(Margin::same(12))
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.label(RichText::new("Video-Codec (auf diesem PC verfügbar)").strong().color(TEXT_PRIMARY));
                        ui.add_space(4.0);
                        for &codec in &self.available_codecs {
                            ui.radio_value(&mut self.codec, codec, codec.label());
                        }
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new("H.265 (HEVC) und AV1 erzeugen deutlich kleinere MP4-Dateien als H.264 bei gleicher Schärfe.")
                                .size(11.5)
                                .color(TEXT_MUTED),
                        );
                    });

                ui.add_space(8.0);

                Frame::default()
                    .fill(BG_CARD)
                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                    .corner_radius(CornerRadius::same(4))
                    .inner_margin(Margin::same(12))
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.label(
                            RichText::new("Bildrate (FPS) & Qualität (CRF)")
                                .strong()
                                .color(TEXT_PRIMARY),
                        );
                        ui.add_space(6.0);

                        ui.horizontal(|ui| {
                            ui.label("FPS:");
                            for preset_fps in [15, 24, 30, 60] {
                                ui.selectable_value(
                                    &mut self.fps,
                                    preset_fps,
                                    format!("{preset_fps}"),
                                );
                            }
                        });
                        ui.add(egui::Slider::new(&mut self.fps, 10..=60).text("Bilder/Sekunde"));

                        ui.add_space(6.0);
                        ui.add(egui::Slider::new(&mut self.crf, 18..=36).text("CRF (Kompression)"));
                        ui.label(
                            RichText::new("Niedriger = höhere Qualität • Höher = kleinere Datei (24–28 empfohlen)")
                                .size(11.5)
                                .color(TEXT_MUTED),
                        );
                    });

                ui.add_space(8.0);

                Frame::default()
                    .fill(BG_CARD)
                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                    .corner_radius(CornerRadius::same(4))
                    .inner_margin(Margin::same(12))
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.label(
                            RichText::new("Webcam-Overlay (Bild-im-Bild)")
                                .strong()
                                .color(TEXT_PRIMARY),
                        );
                        ui.add_space(4.0);
                        ui.checkbox(
                            &mut self.webcam_pip_enabled,
                            "Webcam gleichzeitig auf den Bildschirm einblenden",
                        );
                        if self.dshow.video_devices.is_empty() {
                            ui.label(RichText::new("Keine Webcam erkannt.").color(STATUS_ERR));
                        } else {
                            let cur_cam = self.active_video_device().unwrap_or_default();
                            egui::ComboBox::from_id_salt("video_cam_dev")
                                .selected_text(cur_cam)
                                .width(280.0)
                                .show_ui(ui, |ui| {
                                    for (i, d) in self.dshow.video_devices.iter().enumerate() {
                                        ui.selectable_value(&mut self.selected_video, Some(i), d);
                                    }
                                });
                            ui.horizontal(|ui| {
                                ui.label("Position:");
                                for corner in WebcamCorner::ALL {
                                    ui.selectable_value(
                                        &mut self.webcam_corner,
                                        corner,
                                        corner.label(),
                                    );
                                }
                            });
                            ui.add(
                                egui::Slider::new(&mut self.webcam_size_pct, 12..=36)
                                    .text("Webcam-Breite (%)"),
                            );
                            if self.webcam_pip_enabled {
                                ui.add_space(6.0);
                                draw_webcam_live_box(
                                    ui,
                                    self.webcam_texture.as_ref(),
                                    self.webcam_preview.error().as_deref(),
                                    Vec2::new(256.0, 144.0),
                                    true,
                                );
                            }
                        }
                    });

                ui.add_space(8.0);

                Frame::default()
                    .fill(BG_CARD)
                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                    .corner_radius(CornerRadius::same(4))
                    .inner_margin(Margin::same(12))
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.label(
                            RichText::new("Mikrofon & Text-Overlay")
                                .strong()
                                .color(TEXT_PRIMARY),
                        );
                        ui.add_space(4.0);
                        ui.checkbox(&mut self.mic_enabled, "Mikrofon mit aufnehmen (AAC 128 kbps)");
                        if self.dshow.audio_devices.is_empty() {
                            ui.label(RichText::new("Kein Mikrofon erkannt.").color(STATUS_ERR));
                        } else {
                            let cur = self.selected_mic_name().unwrap_or_default();
                            let prev_sel = self.selected_audio;
                            egui::ComboBox::from_id_salt("video_audio_dev")
                                .selected_text(cur)
                                .width(320.0)
                                .show_ui(ui, |ui| {
                                    for (i, d) in self.dshow.audio_devices.iter().enumerate() {
                                        ui.selectable_value(&mut self.selected_audio, Some(i), d);
                                    }
                                });
                            if self.selected_audio != prev_sel {
                                let name = self.selected_mic_name();
                                self.audio_monitor.switch_mic(name.as_deref());
                            }
                            ui.add_space(4.0);
                            ui.horizontal(|ui| {
                                ui.label(RichText::new("Live-Sprachpegel:").size(11.5).color(TEXT_MUTED));
                                let (rect, _) =
                                    ui.allocate_exact_size(Vec2::new(160.0, 10.0), Sense::hover());
                                ui.painter().rect_filled(
                                    rect,
                                    CornerRadius::same(2),
                                    Color32::from_rgb(24, 28, 34),
                                );
                                let fill_w = (160.0 * mic_level).max(0.0);
                                if fill_w > 1.0 {
                                    let col = if mic_level > 0.8 {
                                        REC_RED
                                    } else if mic_level > 0.45 {
                                        PAUSE_AMBER
                                    } else {
                                        STATUS_OK
                                    };
                                    ui.painter().rect_filled(
                                        egui::Rect::from_min_size(
                                            rect.min,
                                            Vec2::new(fill_w, rect.height()),
                                        ),
                                        CornerRadius::same(2),
                                        col,
                                    );
                                }
                            });
                        }
                        ui.add_space(6.0);
                        ui.checkbox(&mut self.text_overlay_enabled, "Text-Wasserzeichen einblenden");
                        if self.text_overlay_enabled {
                            ui.text_edit_singleline(&mut self.overlay_text);
                        }
                    });
            });

            if locked {
                ui.add_space(8.0);
                ui.label(
                    RichText::new("Hinweis: Während einer laufenden Aufnahme sind Videoeinstellungen gesperrt.")
                        .color(PAUSE_AMBER),
                );
            }
        });
    }

    fn render_image_page(&mut self, ui: &mut egui::Ui) {
        let tr = strings(self.lang);
        ui.heading(RichText::new(tr.image_title).color(TEXT_PRIMARY));
        ui.add_space(10.0);

        Frame::default()
            .fill(BG_CARD)
            .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
            .corner_radius(CornerRadius::same(4))
            .inner_margin(Margin::same(14))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.label(RichText::new("Dateiformat").strong().color(TEXT_PRIMARY));
                ui.add_space(6.0);
                for fmt in ShotFormat::ALL {
                    ui.radio_value(&mut self.shot_format, fmt, fmt.label());
                }
                ui.add_space(12.0);
                if ui.button("📷 Jetzt Screenshot aufnehmen (F11)").clicked() {
                    self.capture_screenshot();
                }
            });
    }

    fn render_about_page(&self, ui: &mut egui::Ui) {
        let tr = strings(self.lang);
        ui.heading(RichText::new(tr.about_title).color(TEXT_PRIMARY));
        ui.add_space(10.0);

        Frame::default()
            .fill(BG_CARD)
            .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
            .corner_radius(CornerRadius::same(4))
            .inner_margin(Margin::same(16))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.label(
                    RichText::new("Screencraft v0.3.0")
                        .size(18.0)
                        .strong()
                        .color(ACCENT_BLUE),
                );
                ui.add_space(4.0);
                ui.label("Schlanker Open-Source Screen-Recorder in Rust mit HEVC/H.265, NVENC, AV1, Webcam-PiP und Live-Audiopegel.");
                ui.add_space(8.0);
                ui.label(RichText::new("Lizenz: MIT").color(TEXT_MUTED));
                ui.label(
                    RichText::new("Capture: xcap, CPAL & FFmpeg • UI: eframe/egui (wgpu)")
                        .color(TEXT_MUTED),
                );
            });
    }

    fn render_video_editor_page(&mut self, ui: &mut egui::Ui) {
        let mut pick_video = false;
        let mut pick_audio = false;
        let mut trigger_export = false;

        // 1) Kopfzeile des Videoschnitt-Studios
        ui.horizontal(|ui| {
            ui.heading(RichText::new("Videoschnitt-Studio").color(TEXT_PRIMARY));
            ui.add_space(10.0);
            if ui.button("📂 Video öffnen...").clicked() {
                pick_video = true;
            }
            if let Some(ref p) = self.editor.path {
                ui.label(
                    RichText::new(format!(
                        "{}  •  {}×{}  •  {}",
                        display_name(p),
                        self.editor.video_w,
                        self.editor.video_h,
                        format_sec_short(self.editor.duration_sec)
                    ))
                    .size(12.0)
                    .color(TEXT_MUTED),
                );
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let can_export = self.editor.path.is_some()
                    && !self.editor.loading
                    && !self.editor.exporting;
                let has_filters = !self.editor.censors.is_empty()
                    || self.editor.audio_mode != AudioMixMode::KeepOriginal
                    || self.editor.original_volume_pct != 100;
                let exp_label = if self.editor.exporting {
                    "Exportiere..."
                } else if has_filters {
                    "Exportieren (Zensur / Audio)"
                } else {
                    "✂ Verlustfrei exportieren"
                };
                if ui
                    .add_enabled(
                        can_export,
                        egui::Button::new(
                            RichText::new(exp_label)
                                .strong()
                                .color(Color32::from_rgb(12, 18, 22)),
                        )
                        .fill(ACCENT_BLUE)
                        .corner_radius(CornerRadius::same(6))
                        .min_size(Vec2::new(165.0, 28.0)),
                    )
                    .clicked()
                {
                    trigger_export = true;
                }
            });
        });

        ui.add_space(8.0);

        if self.editor.path.is_none() {
            Frame::default()
                .fill(BG_CARD)
                .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::same(24))
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.vertical_centered(|ui| {
                        ui.label(
                            RichText::new("Kein Video geladen")
                                .size(15.0)
                                .strong()
                                .color(TEXT_PRIMARY),
                        );
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(
                                "Wähle eine Aufnahme, um sie per Timeline zu verkürzen, Bereiche per Maus zu zensieren oder eine Tonspur hinzuzufügen.",
                            )
                            .color(TEXT_MUTED),
                        );
                        ui.add_space(12.0);
                        if ui.button("📂 Videodatei auswählen...").clicked() {
                            pick_video = true;
                        }
                    });
                });
        } else {
            // 2) Oberer Bereich: Links Videovorschau (mit Maus-Zensur), rechts Zensur/Tonspur-Inspector
            ui.horizontal_top(|ui| {
                // --- Linke Spalte: Videovorschau + Transport ---
                ui.vertical(|ui| {
                    let preview_size = Vec2::new(384.0, 216.0);
                    let (p_rect, p_resp) =
                        ui.allocate_exact_size(preview_size, Sense::click_and_drag());
                    ui.painter().rect_filled(
                        p_rect,
                        CornerRadius::same(6),
                        Color32::from_rgb(14, 17, 22),
                    );

                    if let Some(ref tex) = self.editor.preview_tex {
                        let uv = egui::Rect::from_min_max(
                            egui::pos2(0.0, 0.0),
                            egui::pos2(1.0, 1.0),
                        );
                        ui.painter()
                            .image(tex.id(), p_rect, uv, Color32::WHITE);
                    } else {
                        let msg = if self.editor.loading {
                            "Analysiere Video, Filmstreifen & Wellenform..."
                        } else {
                            "Vorschau wird geladen..."
                        };
                        ui.painter().text(
                            p_rect.center(),
                            Align2::CENTER_CENTER,
                            msg,
                            FontId::proportional(12.5),
                            TEXT_MUTED,
                        );
                    }

                    // Existierende Zensur-Boxen live über dem Vorschaubild zeichnen
                    let now_t = self.editor.playhead_sec;
                    for (idx, c) in self.editor.censors.iter().enumerate() {
                        let visible =
                            c.full_duration || (now_t >= c.start_sec && now_t <= c.end_sec);
                        let bx = p_rect.left() + c.x * p_rect.width();
                        let by = p_rect.top() + c.y * p_rect.height();
                        let bw = (c.w * p_rect.width()).max(6.0);
                        let bh = (c.h * p_rect.height()).max(6.0);
                        let crect = egui::Rect::from_min_size(egui::pos2(bx, by), Vec2::new(bw, bh));

                        let fill = if !visible {
                            Color32::from_rgba_unmultiplied(245, 158, 11, 20)
                        } else {
                            match c.style {
                                CensorStyle::BlackBox => Color32::from_rgba_unmultiplied(10, 12, 16, 235),
                                CensorStyle::Blur => Color32::from_rgba_unmultiplied(245, 158, 11, 110),
                                CensorStyle::Pixelate => Color32::from_rgba_unmultiplied(20, 184, 166, 110),
                            }
                        };
                        ui.painter().rect_filled(crect, CornerRadius::same(2), fill);
                        ui.painter().rect_stroke(
                            crect,
                            CornerRadius::same(2),
                            Stroke::new(
                                if visible { 1.6_f32 } else { 1.0_f32 },
                                if visible { PAUSE_AMBER } else { TEXT_MUTED },
                            ),
                            egui::StrokeKind::Inside,
                        );
                        ui.painter().text(
                            crect.center(),
                            Align2::CENTER_CENTER,
                            format!("#{} {}", idx + 1, c.style.short_label()),
                            FontId::proportional(10.5),
                            Color32::WHITE,
                        );
                    }

                    // Maus-Drag direkt über der Vorschau -> neue Zensur-Box aufziehen!
                    if p_resp.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
                    }
                    if p_resp.drag_started() {
                        self.editor.censor_drag_start = p_resp.interact_pointer_pos();
                        self.editor.censor_drag_cur = self.editor.censor_drag_start;
                    }
                    if p_resp.dragged() {
                        if let Some(pos) = p_resp.interact_pointer_pos() {
                            self.editor.censor_drag_cur = Some(pos);
                        }
                    }
                    if let (Some(a), Some(b)) =
                        (self.editor.censor_drag_start, self.editor.censor_drag_cur)
                    {
                        let sel = egui::Rect::from_two_pos(a, b).intersect(p_rect);
                        ui.painter().rect_filled(
                            sel,
                            CornerRadius::same(2),
                            Color32::from_rgba_unmultiplied(245, 158, 11, 80),
                        );
                        ui.painter().rect_stroke(
                            sel,
                            CornerRadius::same(2),
                            Stroke::new(1.5_f32, PAUSE_AMBER),
                            egui::StrokeKind::Inside,
                        );
                        if p_resp.drag_stopped() {
                            if sel.width() >= 10.0 && sel.height() >= 10.0 {
                                self.editor.censors.push(CensorRegion {
                                    x: (sel.left() - p_rect.left()) / p_rect.width(),
                                    y: (sel.top() - p_rect.top()) / p_rect.height(),
                                    w: sel.width() / p_rect.width(),
                                    h: sel.height() / p_rect.height(),
                                    start_sec: self.editor.playhead_sec,
                                    end_sec: (self.editor.playhead_sec + 4.0)
                                        .min(self.editor.duration_sec),
                                    full_duration: true,
                                    style: self.editor.new_censor_style,
                                });
                                self.editor.inspector_tab = EditorInspectorTab::Zensur;
                            }
                            self.editor.censor_drag_start = None;
                            self.editor.censor_drag_cur = None;
                        }
                    }

                    ui.painter().rect_stroke(
                        p_rect,
                        CornerRadius::same(6),
                        Stroke::new(1.0_f32, BORDER_SUBTLE),
                        egui::StrokeKind::Inside,
                    );

                    ui.add_space(5.0);
                    // Transport-Leiste unter der Vorschau
                    ui.horizontal(|ui| {
                        let play_lbl = if self.editor.playing { "⏸" } else { "▶" };
                        if ui
                            .button(RichText::new(play_lbl).strong())
                            .on_hover_text("Vorschau abspielen / pausieren")
                            .clicked()
                        {
                            self.editor.playing = !self.editor.playing;
                            self.editor.last_play_tick = Instant::now();
                        }
                        if ui.button("◀ -1s").clicked() {
                            self.editor.playing = false;
                            let t = self.editor.playhead_sec - 1.0;
                            self.editor.request_preview_at(t);
                        }
                        if ui.button("+1s ▶").clicked() {
                            self.editor.playing = false;
                            let t = self.editor.playhead_sec + 1.0;
                            self.editor.request_preview_at(t);
                        }
                        ui.add_space(4.0);
                        if ui
                            .button("[ Start")
                            .on_hover_text("Schnitt-Start auf aktuelle Position setzen")
                            .clicked()
                        {
                            self.editor.start_sec = self
                                .editor
                                .playhead_sec
                                .min((self.editor.end_sec - 0.1).max(0.0));
                        }
                        if ui
                            .button("Ende ]")
                            .on_hover_text("Schnitt-Ende auf aktuelle Position setzen")
                            .clicked()
                        {
                            self.editor.end_sec = self
                                .editor
                                .playhead_sec
                                .max((self.editor.start_sec + 0.1).min(self.editor.duration_sec));
                        }
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(format!(
                                "{} / {}",
                                format_sec_short(self.editor.playhead_sec),
                                format_sec_short(self.editor.duration_sec)
                            ))
                            .monospace()
                            .size(11.5)
                            .color(TEXT_PRIMARY),
                        );
                    });
                });

                ui.add_space(10.0);

                // --- Rechte Spalte: Inspector (Zensur & Tonspur) ---
                Frame::default()
                    .fill(BG_CARD)
                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                    .corner_radius(CornerRadius::same(7))
                    .inner_margin(Margin::same(10))
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width().max(220.0));
                        ui.set_min_height(236.0);

                        ui.horizontal(|ui| {
                            ui.selectable_value(
                                &mut self.editor.inspector_tab,
                                EditorInspectorTab::Zensur,
                                format!("Zensieren ({})", self.editor.censors.len()),
                            );
                            ui.selectable_value(
                                &mut self.editor.inspector_tab,
                                EditorInspectorTab::Tonspur,
                                "Tonspur & Audio",
                            );
                        });
                        ui.separator();

                        match self.editor.inspector_tab {
                            EditorInspectorTab::Zensur => {
                                ui.label(
                                    RichText::new(
                                        "Ziehe mit der Maus ein Rechteck direkt im Videobild auf.",
                                    )
                                    .size(11.5)
                                    .color(TEXT_MUTED),
                                );
                                ui.add_space(4.0);
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new("Stil:").size(12.0));
                                    for st in CensorStyle::ALL {
                                        ui.selectable_value(
                                            &mut self.editor.new_censor_style,
                                            st,
                                            st.short_label(),
                                        );
                                    }
                                });
                                ui.add_space(6.0);

                                let mut remove_idx: Option<usize> = None;
                                let dur = self.editor.duration_sec.max(0.2);
                                let ph = self.editor.playhead_sec;
                                ScrollArea::vertical()
                                    .id_salt("censor_list_scroll")
                                    .max_height(145.0)
                                    .show(ui, |ui| {
                                        if self.editor.censors.is_empty() {
                                            ui.label(
                                                RichText::new("Noch keine Zensur-Bereiche.")
                                                    .size(11.5)
                                                    .color(TEXT_MUTED),
                                            );
                                        }
                                        for (i, c) in self.editor.censors.iter_mut().enumerate() {
                                            Frame::default()
                                                .fill(BG_WINDOW)
                                                .corner_radius(CornerRadius::same(5))
                                                .inner_margin(Margin::same(6))
                                                .show(ui, |ui| {
                                                    ui.horizontal(|ui| {
                                                        ui.label(
                                                            RichText::new(format!("#{}", i + 1))
                                                                .strong()
                                                                .color(PAUSE_AMBER),
                                                        );
                                                        egui::ComboBox::from_id_salt(("cs_st", i))
                                                            .selected_text(c.style.short_label())
                                                            .width(72.0)
                                                            .show_ui(ui, |ui| {
                                                                for st in CensorStyle::ALL {
                                                                    ui.selectable_value(
                                                                        &mut c.style,
                                                                        st,
                                                                        st.label(),
                                                                    );
                                                                }
                                                            });
                                                        ui.checkbox(
                                                            &mut c.full_duration,
                                                            "Ganzes Video",
                                                        );
                                                        if ui.button("×").clicked() {
                                                            remove_idx = Some(i);
                                                        }
                                                    });
                                                    if !c.full_duration {
                                                        ui.horizontal(|ui| {
                                                            ui.label(
                                                                RichText::new("Von:").size(11.0),
                                                            );
                                                            ui.add(
                                                                egui::DragValue::new(
                                                                    &mut c.start_sec,
                                                                )
                                                                .speed(0.1)
                                                                .range(0.0..=dur),
                                                            );
                                                            if ui.small_button("Jetzt").clicked() {
                                                                c.start_sec = ph;
                                                            }
                                                            ui.label(
                                                                RichText::new("Bis:").size(11.0),
                                                            );
                                                            ui.add(
                                                                egui::DragValue::new(
                                                                    &mut c.end_sec,
                                                                )
                                                                .speed(0.1)
                                                                .range(0.0..=dur),
                                                            );
                                                            if ui.small_button("Jetzt").clicked() {
                                                                c.end_sec = ph;
                                                            }
                                                        });
                                                    }
                                                });
                                            ui.add_space(4.0);
                                        }
                                    });
                                if let Some(idx) = remove_idx {
                                    self.editor.censors.remove(idx);
                                }
                            }
                            EditorInspectorTab::Tonspur => {
                                egui::ComboBox::from_id_salt("editor_audio_mode")
                                    .selected_text(self.editor.audio_mode.label())
                                    .width(235.0)
                                    .show_ui(ui, |ui| {
                                        for m in [
                                            AudioMixMode::KeepOriginal,
                                            AudioMixMode::MuteOriginal,
                                            AudioMixMode::MixExtra,
                                            AudioMixMode::ReplaceWithExtra,
                                        ] {
                                            ui.selectable_value(
                                                &mut self.editor.audio_mode,
                                                m,
                                                m.label(),
                                            );
                                        }
                                    });

                                ui.add_space(8.0);
                                if matches!(
                                    self.editor.audio_mode,
                                    AudioMixMode::KeepOriginal | AudioMixMode::MixExtra
                                ) {
                                    ui.add(
                                        egui::Slider::new(
                                            &mut self.editor.original_volume_pct,
                                            0..=200,
                                        )
                                        .text("Originalton (%)"),
                                    );
                                }

                                ui.add_space(6.0);
                                ui.horizontal(|ui| {
                                    if ui.button("🎵 Tonspur wählen (.mp3/.wav)...").clicked() {
                                        pick_audio = true;
                                    }
                                    if self.editor.extra_audio_path.is_some()
                                        && ui.button("×").clicked()
                                    {
                                        self.editor.extra_audio_path = None;
                                        self.editor.extra_waveform.clear();
                                        self.editor.audio_mode = AudioMixMode::KeepOriginal;
                                    }
                                });
                                if let Some(ref ap) = self.editor.extra_audio_path {
                                    ui.label(
                                        RichText::new(display_name(ap))
                                            .size(11.5)
                                            .color(PAUSE_AMBER),
                                    );
                                    ui.add(
                                        egui::Slider::new(
                                            &mut self.editor.extra_volume_pct,
                                            0..=200,
                                        )
                                        .text("Zusatzton (%)"),
                                    );
                                }
                            }
                        }
                    });
            });

            ui.add_space(8.0);

            // 3) Zoombare & Scrollbare Multi-Track-Timeline (Zeitleiste + Filmstreifen + Audio-Wellenform)
            Frame::default()
                .fill(BG_CARD)
                .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                .corner_radius(CornerRadius::same(7))
                .inner_margin(Margin::same(8))
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width());

                    // Timeline-Steuerleiste (Schnittbereich + Zoom-Buttons)
                    ui.horizontal(|ui| {
                        let cut_len = (self.editor.end_sec - self.editor.start_sec).max(0.0);
                        ui.label(
                            RichText::new(format!(
                                "Schnitt: {} → {}  (Dauer: {})",
                                format_sec_short(self.editor.start_sec),
                                format_sec_short(self.editor.end_sec),
                                format_sec_short(cut_len)
                            ))
                            .size(12.0)
                            .strong()
                            .color(ACCENT_BLUE),
                        );
                        if ui.small_button("Zurücksetzen").clicked() {
                            self.editor.start_sec = 0.0;
                            self.editor.end_sec = self.editor.duration_sec;
                        }

                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.small_button("100%").clicked() {
                                self.editor.zoom = 1.0;
                            }
                            if ui.small_button("+").clicked() {
                                self.editor.zoom = (self.editor.zoom * 1.4).clamp(1.0, 20.0);
                            }
                            ui.label(
                                RichText::new(format!("Zoom: {:.1}×", self.editor.zoom))
                                    .size(11.5)
                                    .color(TEXT_MUTED),
                            );
                            if ui.small_button("-").clicked() {
                                self.editor.zoom = (self.editor.zoom / 1.4).clamp(1.0, 20.0);
                            }
                            ui.label(
                                RichText::new("(Mausrad = Zoom)")
                                    .size(10.5)
                                    .color(TEXT_MUTED),
                            );
                        });
                    });

                    ui.add_space(4.0);

                    let viewport_w = ui.available_width().max(320.0);
                    let total_w = (viewport_w * self.editor.zoom).max(viewport_w);
                    let has_extra_track = self.editor.extra_audio_path.is_some();
                    let ruler_h = 20.0_f32;
                    let video_h = 46.0_f32;
                    let audio_h = 44.0_f32;
                    let extra_h = if has_extra_track { 34.0_f32 } else { 0.0 };
                    let track_gap = 4.0_f32;
                    let total_h = ruler_h
                        + track_gap
                        + video_h
                        + track_gap
                        + audio_h
                        + if has_extra_track {
                            track_gap + extra_h
                        } else {
                            0.0
                        };

                    let mut next_playhead: Option<f64> = None;

                    ScrollArea::horizontal()
                        .id_salt("timeline_h_scroll")
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            let (tl_rect, tl_resp) = ui.allocate_exact_size(
                                Vec2::new(total_w, total_h),
                                Sense::click_and_drag(),
                            );

                            // Mausrad über Timeline -> hinein- & herauszoomen!
                            if tl_resp.hovered() {
                                let scroll_y = ui.input(|i| i.raw_scroll_delta.y);
                                if scroll_y.abs() > 0.5 {
                                    let factor = if scroll_y > 0.0 { 1.18 } else { 1.0 / 1.18 };
                                    self.editor.zoom =
                                        (self.editor.zoom * factor).clamp(1.0, 20.0);
                                }
                            }

                            let dur = self.editor.duration_sec.max(0.1);
                            let sec_to_x = |s: f64| -> f32 {
                                tl_rect.left()
                                    + ((s / dur).clamp(0.0, 1.0) as f32) * tl_rect.width()
                            };
                            let x_to_sec = |x: f32| -> f64 {
                                (((x - tl_rect.left()) / tl_rect.width()).clamp(0.0, 1.0) as f64)
                                    * dur
                            };

                            let start_x = sec_to_x(self.editor.start_sec);
                            let end_x = sec_to_x(self.editor.end_sec);

                            // 1) Zeitleiste (Ruler)
                            let ruler_rect = egui::Rect::from_min_size(
                                tl_rect.min,
                                Vec2::new(tl_rect.width(), ruler_h),
                            );
                            ui.painter().rect_filled(
                                ruler_rect,
                                CornerRadius::same(3),
                                Color32::from_rgb(18, 22, 29),
                            );

                            let px_per_sec = tl_rect.width() as f64 / dur;
                            let step = if px_per_sec > 180.0 {
                                0.5
                            } else if px_per_sec > 75.0 {
                                1.0
                            } else if px_per_sec > 35.0 {
                                2.0
                            } else if px_per_sec > 14.0 {
                                5.0
                            } else if px_per_sec > 6.0 {
                                10.0
                            } else {
                                30.0
                            };
                            let mut t = 0.0_f64;
                            while t <= dur + 0.001 {
                                let x = sec_to_x(t);
                                ui.painter().line_segment(
                                    [
                                        egui::pos2(x, ruler_rect.bottom() - 6.0),
                                        egui::pos2(x, ruler_rect.bottom()),
                                    ],
                                    Stroke::new(1.0_f32, TEXT_MUTED),
                                );
                                ui.painter().text(
                                    egui::pos2(x + 3.0, ruler_rect.top() + 3.0),
                                    Align2::LEFT_TOP,
                                    format_sec_short(t),
                                    FontId::proportional(10.0),
                                    TEXT_MUTED,
                                );
                                t += step;
                            }

                            // 2) Spur 1: Video-Filmstreifen (Thumbnails)
                            let vid_rect = egui::Rect::from_min_size(
                                egui::pos2(tl_rect.left(), ruler_rect.bottom() + track_gap),
                                Vec2::new(tl_rect.width(), video_h),
                            );
                            ui.painter().rect_filled(
                                vid_rect,
                                CornerRadius::same(4),
                                Color32::from_rgb(20, 25, 34),
                            );
                            if !self.editor.thumb_textures.is_empty() {
                                let uv = egui::Rect::from_min_max(
                                    egui::pos2(0.0, 0.0),
                                    egui::pos2(1.0, 1.0),
                                );
                                let count = self.editor.thumb_textures.len();
                                let tile_w = vid_rect.width() / count as f32;
                                for (i, tex) in self.editor.thumb_textures.iter().enumerate() {
                                    let tr = egui::Rect::from_min_size(
                                        egui::pos2(vid_rect.left() + i as f32 * tile_w, vid_rect.top()),
                                        Vec2::new(tile_w, vid_rect.height()),
                                    );
                                    ui.painter().image(tex.id(), tr, uv, Color32::WHITE);
                                }
                            } else {
                                ui.painter().text(
                                    vid_rect.center(),
                                    Align2::CENTER_CENTER,
                                    "Video-Filmstreifen wird erzeugt...",
                                    FontId::proportional(11.5),
                                    TEXT_MUTED,
                                );
                            }

                            // Zensur-Zeitbalken auf der Videospur
                            for c in &self.editor.censors {
                                let cs = if c.full_duration { 0.0 } else { c.start_sec };
                                let ce = if c.full_duration { dur } else { c.end_sec };
                                let cx0 = sec_to_x(cs);
                                let cx1 = sec_to_x(ce).max(cx0 + 4.0);
                                let bar = egui::Rect::from_min_max(
                                    egui::pos2(cx0, vid_rect.bottom() - 6.0),
                                    egui::pos2(cx1, vid_rect.bottom() - 1.0),
                                );
                                ui.painter()
                                    .rect_filled(bar, CornerRadius::same(2), PAUSE_AMBER);
                            }

                            // 3) Spur 2: Echte Audio-Wellenform (Originalton)
                            let aud_rect = egui::Rect::from_min_size(
                                egui::pos2(tl_rect.left(), vid_rect.bottom() + track_gap),
                                Vec2::new(tl_rect.width(), audio_h),
                            );
                            ui.painter().rect_filled(
                                aud_rect,
                                CornerRadius::same(4),
                                Color32::from_rgb(16, 22, 28),
                            );
                            let muted_orig = matches!(
                                self.editor.audio_mode,
                                AudioMixMode::MuteOriginal | AudioMixMode::ReplaceWithExtra
                            );
                            if !self.editor.waveform.is_empty() {
                                let wf_col = if muted_orig {
                                    Color32::from_rgb(70, 78, 90)
                                } else {
                                    ACCENT_BLUE
                                };
                                draw_waveform_bars(ui.painter(), aud_rect, &self.editor.waveform, wf_col);
                            } else {
                                ui.painter().text(
                                    aud_rect.center(),
                                    Align2::CENTER_CENTER,
                                    if self.editor.has_audio {
                                        "Audio-Wellenform wird analysiert..."
                                    } else {
                                        "Keine Original-Tonspur im Video"
                                    },
                                    FontId::proportional(11.0),
                                    TEXT_MUTED,
                                );
                            }
                            ui.painter().text(
                                egui::pos2(aud_rect.left() + 6.0, aud_rect.top() + 3.0),
                                Align2::LEFT_TOP,
                                if muted_orig {
                                    "Originalton (stumm)"
                                } else {
                                    "Originalton"
                                },
                                FontId::proportional(10.0),
                                Color32::from_rgba_unmultiplied(230, 236, 244, 180),
                            );

                            // 4) Spur 3 (optional): Zusatz-Tonspur-Wellenform
                            let mut bottom_y = aud_rect.bottom();
                            if has_extra_track {
                                let ext_rect = egui::Rect::from_min_size(
                                    egui::pos2(tl_rect.left(), aud_rect.bottom() + track_gap),
                                    Vec2::new(tl_rect.width(), extra_h),
                                );
                                bottom_y = ext_rect.bottom();
                                ui.painter().rect_filled(
                                    ext_rect,
                                    CornerRadius::same(4),
                                    Color32::from_rgb(24, 21, 16),
                                );
                                if !self.editor.extra_waveform.is_empty() {
                                    draw_waveform_bars(
                                        ui.painter(),
                                        ext_rect,
                                        &self.editor.extra_waveform,
                                        PAUSE_AMBER,
                                    );
                                }
                                if let Some(ref ap) = self.editor.extra_audio_path {
                                    ui.painter().text(
                                        egui::pos2(ext_rect.left() + 6.0, ext_rect.top() + 3.0),
                                        Align2::LEFT_TOP,
                                        format!("Zusatzton: {}", display_name(ap)),
                                        FontId::proportional(10.0),
                                        PAUSE_AMBER,
                                    );
                                }
                            }

                            // Abgedunkelte Bereiche außerhalb des Schnittfensters [Start .. Ende]
                            let tracks_top = vid_rect.top();
                            let dim = Color32::from_black_alpha(150);
                            if start_x > tl_rect.left() {
                                ui.painter().rect_filled(
                                    egui::Rect::from_min_max(
                                        egui::pos2(tl_rect.left(), tracks_top),
                                        egui::pos2(start_x, bottom_y),
                                    ),
                                    CornerRadius::ZERO,
                                    dim,
                                );
                            }
                            if end_x < tl_rect.right() {
                                ui.painter().rect_filled(
                                    egui::Rect::from_min_max(
                                        egui::pos2(end_x, tracks_top),
                                        egui::pos2(tl_rect.right(), bottom_y),
                                    ),
                                    CornerRadius::ZERO,
                                    dim,
                                );
                            }

                            // Ziehbare Start- & Ende-Griffe (Türkis)
                            for hx in [start_x, end_x] {
                                let handle = egui::Rect::from_min_max(
                                    egui::pos2(hx - 4.0, tracks_top),
                                    egui::pos2(hx + 4.0, bottom_y),
                                );
                                ui.painter().rect_filled(
                                    handle,
                                    CornerRadius::same(2),
                                    ACCENT_BLUE,
                                );
                            }

                            // Roter Playhead über alle Spuren
                            let ph_x = sec_to_x(self.editor.playhead_sec);
                            ui.painter().line_segment(
                                [
                                    egui::pos2(ph_x, ruler_rect.top()),
                                    egui::pos2(ph_x, bottom_y),
                                ],
                                Stroke::new(2.0_f32, REC_RED),
                            );
                            let head = egui::Rect::from_center_size(
                                egui::pos2(ph_x, ruler_rect.top() + 5.0),
                                Vec2::new(10.0, 10.0),
                            );
                            ui.painter()
                                .rect_filled(head, CornerRadius::same(2), REC_RED);

                            // Interaktion: Klick / Ziehen für Trim-Griffe oder Playhead
                            if let Some(hover_pos) = tl_resp.hover_pos() {
                                if (hover_pos.x - start_x).abs() <= 8.0
                                    || (hover_pos.x - end_x).abs() <= 8.0
                                {
                                    ui.ctx()
                                        .set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                                }
                            }
                            if tl_resp.drag_started() || tl_resp.clicked() {
                                if let Some(pos) = tl_resp.interact_pointer_pos() {
                                    self.editor.playing = false;
                                    if (pos.x - start_x).abs() <= 9.0 && pos.y >= tracks_top {
                                        self.editor.timeline_drag = TimelineDragKind::TrimStart;
                                    } else if (pos.x - end_x).abs() <= 9.0 && pos.y >= tracks_top {
                                        self.editor.timeline_drag = TimelineDragKind::TrimEnd;
                                    } else {
                                        self.editor.timeline_drag = TimelineDragKind::Playhead;
                                        next_playhead = Some(x_to_sec(pos.x));
                                    }
                                }
                            }
                            if tl_resp.dragged() {
                                if let Some(pos) = tl_resp.interact_pointer_pos() {
                                    let sec = x_to_sec(pos.x);
                                    match self.editor.timeline_drag {
                                        TimelineDragKind::TrimStart => {
                                            self.editor.start_sec =
                                                sec.clamp(0.0, (self.editor.end_sec - 0.1).max(0.0));
                                            next_playhead = Some(self.editor.start_sec);
                                        }
                                        TimelineDragKind::TrimEnd => {
                                            self.editor.end_sec = sec.clamp(
                                                (self.editor.start_sec + 0.1).min(dur),
                                                dur,
                                            );
                                            next_playhead = Some(self.editor.end_sec);
                                        }
                                        TimelineDragKind::Playhead => {
                                            next_playhead = Some(sec);
                                        }
                                        TimelineDragKind::None => {}
                                    }
                                }
                            }
                            if tl_resp.drag_stopped() {
                                self.editor.timeline_drag = TimelineDragKind::None;
                            }
                        });

                    if let Some(ph) = next_playhead {
                        self.editor.request_preview_at(ph);
                    }
                });
        }

        if pick_video {
            if let Some(path) = rfd::FileDialog::new()
                .set_directory(&self.output_dir)
                .add_filter("Video", &["mp4", "mkv", "webm", "mov", "avi"])
                .pick_file()
            {
                self.editor.load_file(path);
            }
        }
        if pick_audio {
            if let Some(path) = rfd::FileDialog::new()
                .set_directory(&self.output_dir)
                .add_filter("Audio", &["mp3", "wav", "m4a", "ogg", "flac"])
                .pick_file()
            {
                self.editor.extra_audio_path = Some(path.clone());
                self.editor.extra_waveform.clear();
                if matches!(
                    self.editor.audio_mode,
                    AudioMixMode::KeepOriginal | AudioMixMode::MuteOriginal
                ) {
                    self.editor.audio_mode = AudioMixMode::MixExtra;
                }
                spawn_extra_waveform(path, Arc::clone(&self.editor.async_slots));
            }
        }
        if trigger_export {
            if let Some(input_path) = self.editor.path.clone() {
                self.editor.exporting = true;
                self.set_status("Exportiere bearbeitetes Video...", false);
                let req = ExportRequest {
                    input_path,
                    start_sec: self.editor.start_sec,
                    end_sec: self.editor.end_sec,
                    duration_sec: self.editor.duration_sec,
                    video_w: self.editor.video_w,
                    video_h: self.editor.video_h,
                    has_original_audio: self.editor.has_audio,
                    censors: self.editor.censors.clone(),
                    audio_mode: self.editor.audio_mode,
                    original_volume_pct: self.editor.original_volume_pct,
                    extra_audio_path: self.editor.extra_audio_path.clone(),
                    extra_volume_pct: self.editor.extra_volume_pct,
                };
                spawn_export(req, Arc::clone(&self.editor.async_slots));
            }
        }
    }

    fn render_modals(&mut self, ctx: &egui::Context) {

        // 2. Rechteck-Bereich Modal
        if self.show_region_modal {
            let mut open = self.show_region_modal;
            let mut start_mouse_pick = false;
            let (_, _, max_w, max_h) = self.target_bounds();

            egui::Window::new("Rechteck-Aufnahmebereich")
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .default_width(350.0)
                .show(ctx, |ui| {
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new("⛶ Mit der Maus auf dem Bildschirm markieren")
                                    .strong()
                                    .color(Color32::WHITE),
                            )
                            .fill(ACCENT_BLUE)
                            .min_size(Vec2::new(ui.available_width(), 32.0)),
                        )
                        .clicked()
                    {
                        start_mouse_pick = true;
                    }
                    ui.add_space(8.0);
                    ui.label(
                        RichText::new(format!("Monitor-Auflösung: {max_w}x{max_h}"))
                            .size(12.0)
                            .color(TEXT_MUTED),
                    );
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if ui.button("1280×720").clicked() {
                            self.region.width = 1280.min(max_w);
                            self.region.height = 720.min(max_h);
                        }
                        if ui.button("1920×1080").clicked() {
                            self.region.width = 1920.min(max_w);
                            self.region.height = 1080.min(max_h);
                        }
                        if ui.button("Zentrieren").clicked() {
                            self.region.x = max_w.saturating_sub(self.region.width) / 2;
                            self.region.y = max_h.saturating_sub(self.region.height) / 2;
                        }
                    });
                    ui.add_space(6.0);
                    egui::Grid::new("region_grid").num_columns(2).show(ui, |ui| {
                        ui.label("X-Offset:");
                        ui.add(
                            egui::DragValue::new(&mut self.region.x)
                                .range(0..=max_w.saturating_sub(2)),
                        );
                        ui.end_row();
                        ui.label("Y-Offset:");
                        ui.add(
                            egui::DragValue::new(&mut self.region.y)
                                .range(0..=max_h.saturating_sub(2)),
                        );
                        ui.end_row();
                        ui.label("Breite:");
                        ui.add(egui::DragValue::new(&mut self.region.width).range(64..=max_w));
                        ui.end_row();
                        ui.label("Höhe:");
                        ui.add(egui::DragValue::new(&mut self.region.height).range(64..=max_h));
                        ui.end_row();
                    });
                    ui.add_space(8.0);
                    if ui.button("Übernehmen").clicked() {
                        self.capture_mode = CaptureMode::ScreenRegion(self.region);
                        self.show_region_modal = false;
                    }
                });
            if !open {
                self.show_region_modal = false;
            }
            if start_mouse_pick {
                self.start_region_picker(ctx);
            }
        }

        // 3. Webcam-Overlay (PiP) Modal
        if self.show_webcam_modal {
            let mut open = self.show_webcam_modal;
            egui::Window::new("Webcam-Overlay (Bild-im-Bild)")
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .default_width(360.0)
                .show(ctx, |ui| {
                    ui.checkbox(
                        &mut self.webcam_pip_enabled,
                        "Webcam gleichzeitig auf Bildschirmaufnahme einblenden",
                    );
                    ui.add_space(6.0);
                    if self.dshow.video_devices.is_empty() {
                        ui.label(RichText::new("Keine Webcam erkannt.").color(STATUS_ERR));
                    } else {
                        let cur = self.active_video_device().unwrap_or_default();
                        ui.label("Kamera:");
                        egui::ComboBox::from_id_salt("modal_cam_dev")
                            .selected_text(cur)
                            .width(300.0)
                            .show_ui(ui, |ui| {
                                for (i, d) in self.dshow.video_devices.iter().enumerate() {
                                    ui.selectable_value(&mut self.selected_video, Some(i), d);
                                }
                            });
                        ui.add_space(6.0);
                        ui.label("Position im Video:");
                        ui.horizontal(|ui| {
                            for c in WebcamCorner::ALL {
                                ui.selectable_value(&mut self.webcam_corner, c, c.label());
                            }
                        });
                        ui.add_space(6.0);
                        ui.add(
                            egui::Slider::new(&mut self.webcam_size_pct, 12..=36)
                                .text("Größe (% der Breite)"),
                        );
                    }
                    ui.add_space(8.0);
                    if ui.button("Fertig").clicked() {
                        self.show_webcam_modal = false;
                    }
                });
            if !open {
                self.show_webcam_modal = false;
            }
        }

        // 4. Text-Overlay Modal
        if self.show_overlay_popup {
            let mut open = self.show_overlay_popup;
            egui::Window::new("Text-Overlay (Wasserzeichen)")
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .default_width(320.0)
                .show(ctx, |ui| {
                    ui.checkbox(&mut self.text_overlay_enabled, "Text unten links einblenden");
                    ui.add_space(6.0);
                    ui.text_edit_singleline(&mut self.overlay_text);
                    ui.add_space(8.0);
                    if ui.button("Fertig").clicked() {
                        self.show_overlay_popup = false;
                    }
                });
            if !open {
                self.show_overlay_popup = false;
            }
        }

        // 6. Bandicam-Style "Aufnahme Einstellungen" (7 Tabs: Ton | Webcam | Maus | Tastendruck | Logo | Text | Optionen)
        if self.show_record_settings {
            let mut open = self.show_record_settings;
            egui::Window::new("Aufnahme Einstellungen")
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .default_width(470.0)
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        let tabs = [
                            (SettingsTab::Ton, "Ton"),
                            (SettingsTab::Webcam, "Webcam"),
                            (SettingsTab::Maus, "Maus"),
                            (SettingsTab::Tastendruck, "Tastendruck"),
                            (SettingsTab::Logo, "Logo"),
                            (SettingsTab::Text, "Text"),
                            (SettingsTab::Optionen, "Optionen"),
                        ];
                        for (tab, label) in tabs {
                            ui.selectable_value(&mut self.settings_tab, tab, label);
                        }
                    });
                    ui.separator();
                    ui.add_space(6.0);

                    match self.settings_tab {
                        SettingsTab::Ton => {
                            let sp_lvl = self.audio_monitor.speaker_level();
                            let mc_lvl = self.audio_monitor.mic_level();

                            // 1) Systemton (Lautsprecher)
                            Frame::default()
                                .fill(BG_WINDOW)
                                .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                                .corner_radius(CornerRadius::same(5))
                                .inner_margin(Margin::same(10))
                                .show(ui, |ui| {
                                    ui.set_min_width(ui.available_width());
                                    let prev_sp_en = self.speaker_enabled;
                                    ui.checkbox(
                                        &mut self.speaker_enabled,
                                        RichText::new("Systemton (Lautsprecher) aufnehmen").strong(),
                                    );
                                    if self.speaker_enabled != prev_sp_en {
                                        let sp_name = self.selected_speaker_name();
                                        self.audio_monitor
                                            .switch_speaker(sp_name.as_deref(), self.speaker_enabled);
                                    }
                                    ui.add_space(4.0);
                                    let cur_sp = self
                                        .selected_speaker
                                        .and_then(|i| self.output_devices.get(i))
                                        .cloned()
                                        .unwrap_or_else(|| "Standard-Ausgabegerät".into());
                                    ui.add_enabled_ui(self.speaker_enabled, |ui| {
                                        egui::ComboBox::from_id_salt("rec_set_speaker")
                                            .selected_text(cur_sp)
                                            .width(380.0)
                                            .show_ui(ui, |ui| {
                                                if ui
                                                    .selectable_label(
                                                        self.selected_speaker.is_none(),
                                                        "Standard-Ausgabegerät",
                                                    )
                                                    .clicked()
                                                {
                                                    self.selected_speaker = None;
                                                    self.audio_monitor.switch_speaker(None, true);
                                                }
                                                for (i, d) in self.output_devices.iter().enumerate() {
                                                    if ui
                                                        .selectable_label(
                                                            self.selected_speaker == Some(i),
                                                            d,
                                                        )
                                                        .clicked()
                                                    {
                                                        self.selected_speaker = Some(i);
                                                        self.audio_monitor
                                                            .switch_speaker(Some(d), true);
                                                    }
                                                }
                                            });
                                        ui.add_space(4.0);
                                        ui.horizontal(|ui| {
                                            ui.label("Lautstärke:");
                                            ui.add(
                                                egui::Slider::new(
                                                    &mut self.speaker_volume_pct,
                                                    0..=200,
                                                )
                                                .suffix("%"),
                                            );
                                        });
                                        draw_mini_level_bar(
                                            ui,
                                            sp_lvl * (self.speaker_volume_pct as f32 / 100.0),
                                            ACCENT_BLUE,
                                        );
                                    });
                                });

                            ui.add_space(6.0);

                            // 2) Mikrofon (Sprache)
                            Frame::default()
                                .fill(BG_WINDOW)
                                .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                                .corner_radius(CornerRadius::same(5))
                                .inner_margin(Margin::same(10))
                                .show(ui, |ui| {
                                    ui.set_min_width(ui.available_width());
                                    ui.checkbox(
                                        &mut self.mic_enabled,
                                        RichText::new("Mikrofon (Sprache) aufnehmen").strong(),
                                    );
                                    ui.add_space(4.0);
                                    let cur_mic = self
                                        .selected_mic_name()
                                        .unwrap_or_else(|| "Kein Mikrofon erkannt".into());
                                    let prev = self.selected_audio;
                                    ui.add_enabled_ui(self.mic_enabled, |ui| {
                                        egui::ComboBox::from_id_salt("rec_set_mic")
                                            .selected_text(cur_mic)
                                            .width(380.0)
                                            .show_ui(ui, |ui| {
                                                for (i, d) in
                                                    self.dshow.audio_devices.iter().enumerate()
                                                {
                                                    ui.selectable_value(
                                                        &mut self.selected_audio,
                                                        Some(i),
                                                        d,
                                                    );
                                                }
                                            });
                                        if self.selected_audio != prev {
                                            let name = self.selected_mic_name();
                                            self.audio_monitor.switch_mic(name.as_deref());
                                        }
                                        ui.add_space(4.0);
                                        ui.horizontal(|ui| {
                                            ui.label("Lautstärke:");
                                            ui.add(
                                                egui::Slider::new(&mut self.mic_volume_pct, 0..=200)
                                                    .suffix("%"),
                                            );
                                        });
                                        draw_mini_level_bar(
                                            ui,
                                            mc_lvl * (self.mic_volume_pct as f32 / 100.0),
                                            PAUSE_AMBER,
                                        );
                                    });
                                });

                            ui.add_space(6.0);
                            if self.speaker_enabled && self.mic_enabled {
                                draw_status_row(
                                    ui,
                                    true,
                                    "Systemton und Mikrofon werden gleichzeitig aufgenommen und gemischt.",
                                );
                            }
                        }
                        SettingsTab::Webcam => {
                            ui.checkbox(&mut self.webcam_pip_enabled, "Webcam-Video hinzufügen");
                            ui.add_space(6.0);
                            Frame::default()
                                .fill(BG_WINDOW)
                                .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                                .corner_radius(CornerRadius::same(5))
                                .inner_margin(Margin::same(10))
                                .show(ui, |ui| {
                                    ui.set_min_width(ui.available_width());
                                    ui.horizontal(|ui| {
                                        ui.label("Webcam:");
                                        let cur = self
                                            .active_video_device()
                                            .unwrap_or_else(|| "Keine Webcam erkannt".into());
                                        egui::ComboBox::from_id_salt("rec_set_cam")
                                            .selected_text(cur)
                                            .width(310.0)
                                            .show_ui(ui, |ui| {
                                                for (i, d) in
                                                    self.dshow.video_devices.iter().enumerate()
                                                {
                                                    ui.selectable_value(
                                                        &mut self.selected_video,
                                                        Some(i),
                                                        d,
                                                    );
                                                }
                                            });
                                    });

                                    ui.add_space(8.0);
                                    ui.label(
                                        RichText::new("Live-Vorschau")
                                            .size(11.5)
                                            .strong()
                                            .color(TEXT_MUTED),
                                    );
                                    ui.add_space(3.0);
                                    draw_webcam_live_box(
                                        ui,
                                        self.webcam_texture.as_ref(),
                                        self.webcam_preview.error().as_deref(),
                                        Vec2::new(320.0, 180.0),
                                        self.active_video_device().is_some(),
                                    );

                                    ui.add_space(8.0);
                                    ui.horizontal(|ui| {
                                        ui.label("Position:");
                                        // Interaktive Bandicam-Positionsvorschau (4 Ecken klickbar, inkl. Live-Bild!)
                                        let (prev_rect, prev_resp) = ui.allocate_exact_size(
                                            Vec2::new(180.0, 104.0),
                                            Sense::click(),
                                        );
                                        ui.painter().rect_filled(
                                            prev_rect,
                                            CornerRadius::same(3),
                                            Color32::from_rgb(38, 42, 48),
                                        );
                                        ui.painter().rect_stroke(
                                            prev_rect,
                                            CornerRadius::same(3),
                                            Stroke::new(1.0_f32, BORDER_SUBTLE),
                                            egui::StrokeKind::Inside,
                                        );
                                        let box_w =
                                            prev_rect.width() * (self.webcam_size_pct as f32 / 100.0);
                                        let box_h = box_w * (9.0 / 16.0);
                                        let pad = 6.0;
                                        let cam_min = match self.webcam_corner {
                                            WebcamCorner::TopLeft => {
                                                egui::pos2(prev_rect.left() + pad, prev_rect.top() + pad)
                                            }
                                            WebcamCorner::TopRight => egui::pos2(
                                                prev_rect.right() - pad - box_w,
                                                prev_rect.top() + pad,
                                            ),
                                            WebcamCorner::BottomLeft => egui::pos2(
                                                prev_rect.left() + pad,
                                                prev_rect.bottom() - pad - box_h,
                                            ),
                                            WebcamCorner::BottomRight => egui::pos2(
                                                prev_rect.right() - pad - box_w,
                                                prev_rect.bottom() - pad - box_h,
                                            ),
                                        };
                                        let pip_rect = egui::Rect::from_min_size(
                                            cam_min,
                                            Vec2::new(box_w, box_h),
                                        );
                                        if let Some(ref tex) = self.webcam_texture {
                                            let uv = egui::Rect::from_min_max(
                                                egui::pos2(0.0, 0.0),
                                                egui::pos2(1.0, 1.0),
                                            );
                                            ui.painter().image(
                                                tex.id(),
                                                pip_rect,
                                                uv,
                                                Color32::WHITE,
                                            );
                                            ui.painter().rect_stroke(
                                                pip_rect,
                                                CornerRadius::same(2),
                                                Stroke::new(1.0_f32, ACCENT_BLUE),
                                                egui::StrokeKind::Outside,
                                            );
                                        } else {
                                            ui.painter().rect_filled(
                                                pip_rect,
                                                CornerRadius::same(2),
                                                Color32::from_rgb(168, 174, 182),
                                            );
                                        }
                                        if prev_resp.clicked() {
                                            if let Some(pos) = prev_resp.interact_pointer_pos() {
                                                let right = pos.x >= prev_rect.center().x;
                                                let bottom = pos.y >= prev_rect.center().y;
                                                self.webcam_corner = match (right, bottom) {
                                                    (false, false) => WebcamCorner::TopLeft,
                                                    (true, false) => WebcamCorner::TopRight,
                                                    (false, true) => WebcamCorner::BottomLeft,
                                                    (true, true) => WebcamCorner::BottomRight,
                                                };
                                            }
                                        }
                                        ui.vertical(|ui| {
                                            for c in WebcamCorner::ALL {
                                                ui.radio_value(
                                                    &mut self.webcam_corner,
                                                    c,
                                                    c.label(),
                                                );
                                            }
                                        });
                                    });
                                    ui.add_space(6.0);
                                    ui.add(
                                        egui::Slider::new(&mut self.webcam_size_pct, 12..=36)
                                            .text("Größe (%)"),
                                    );
                                });
                        }
                        SettingsTab::Maus => {
                            ui.horizontal(|ui| {
                                ui.vertical(|ui| {
                                    ui.checkbox(&mut self.mouse_show_cursor, "Mauszeiger anzeigen");
                                    ui.add_enabled(
                                        self.mouse_show_cursor,
                                        egui::Slider::new(&mut self.mouse_cursor_size, 50..=200)
                                            .text("Größe %"),
                                    );
                                    ui.add_space(6.0);
                                    ui.checkbox(
                                        &mut self.mouse_click_effects,
                                        "Mausklick-Effekte",
                                    );
                                    ui.horizontal(|ui| {
                                        ui.label("Linksklick:");
                                        ui.color_edit_button_srgba(&mut self.mouse_left_color);
                                        ui.label("Rechtsklick:");
                                        ui.color_edit_button_srgba(&mut self.mouse_right_color);
                                    });
                                    ui.add_space(6.0);
                                    ui.checkbox(
                                        &mut self.mouse_highlight,
                                        "Mauszeiger hervorheben",
                                    );
                                    ui.horizontal(|ui| {
                                        ui.label("Farbe:");
                                        ui.color_edit_button_srgba(&mut self.mouse_highlight_color);
                                    });
                                    ui.add(
                                        egui::Slider::new(
                                            &mut self.mouse_highlight_opacity,
                                            10..=90,
                                        )
                                        .text("Deckkraft %"),
                                    );
                                });

                                ui.add_space(12.0);
                                ui.vertical(|ui| {
                                    ui.label("Vorschau");
                                    let (pr, _) = ui.allocate_exact_size(
                                        Vec2::new(132.0, 132.0),
                                        Sense::hover(),
                                    );
                                    // Schachbrett-Vorschau wie in Bandicam
                                    let cell = 11.0_f32;
                                    for gy in 0..12 {
                                        for gx in 0..12 {
                                            let c = if (gx + gy) % 2 == 0 {
                                                Color32::from_rgb(198, 198, 198)
                                            } else {
                                                Color32::from_rgb(238, 238, 238)
                                            };
                                            let cr = egui::Rect::from_min_size(
                                                egui::pos2(
                                                    pr.left() + gx as f32 * cell,
                                                    pr.top() + gy as f32 * cell,
                                                ),
                                                Vec2::splat(cell),
                                            );
                                            ui.painter().rect_filled(cr, CornerRadius::ZERO, c);
                                        }
                                    }
                                    if self.mouse_highlight {
                                        let alpha = ((self.mouse_highlight_opacity as f32 / 100.0)
                                            * 255.0) as u8;
                                        let hc = Color32::from_rgba_unmultiplied(
                                            self.mouse_highlight_color.r(),
                                            self.mouse_highlight_color.g(),
                                            self.mouse_highlight_color.b(),
                                            alpha,
                                        );
                                        ui.painter().circle_filled(pr.center(), 24.0, hc);
                                    }
                                    if self.mouse_click_effects {
                                        ui.painter().circle_stroke(
                                            pr.center(),
                                            16.0,
                                            Stroke::new(2.0_f32, self.mouse_left_color),
                                        );
                                    }
                                    if self.mouse_show_cursor {
                                        draw_mouse_click_icon(
                                            ui.painter(),
                                            pr.center(),
                                            Color32::from_rgb(24, 28, 34),
                                        );
                                    }
                                });
                            });
                        }
                        SettingsTab::Tastendruck => {
                            ui.label("Tastenkürzel bei aktivem Screencraft-Fenster:");
                            ui.add_space(6.0);
                            ui.label("• F12  →  Aufnahme starten / stoppen");
                            ui.label("• F9   →  Aufnahme pausieren / fortsetzen");
                            ui.label("• F11  →  Screenshot aufnehmen");
                            ui.label("• ESC  →  Maus-Bereichsauswahl abbrechen");
                        }
                        SettingsTab::Logo => {
                            ui.label("Text- oder Logo-Einblendungen laufen verlustarm über FFmpeg.");
                            ui.add_space(6.0);
                            ui.label(
                                RichText::new("Tipp: Nutze den Tab 'Text' für ein sofort aktives Wasserzeichen.")
                                    .color(TEXT_MUTED),
                            );
                        }
                        SettingsTab::Text => {
                            ui.checkbox(
                                &mut self.text_overlay_enabled,
                                "Text-Overlay im Video einblenden",
                            );
                            ui.add_space(6.0);
                            ui.label("Text (unten links):");
                            ui.text_edit_singleline(&mut self.overlay_text);
                        }
                        SettingsTab::Optionen => {
                            ui.checkbox(
                                &mut self.show_red_border,
                                "Aufnahmerahmen (rot/blau) auf Bildschirm anzeigen",
                            );
                            ui.checkbox(
                                &mut self.auto_stop_enabled,
                                "Auto-Stopp Timer aktivieren",
                            );
                            if self.auto_stop_enabled {
                                ui.horizontal(|ui| {
                                    ui.label("Stoppen nach (Sek.):");
                                    ui.add(
                                        egui::DragValue::new(&mut self.auto_stop_seconds)
                                            .range(5..=86_400),
                                    );
                                });
                            }
                        }
                    }

                    ui.add_space(12.0);
                    ui.separator();
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.button("Abbrechen").clicked() {
                            self.show_record_settings = false;
                        }
                        if ui
                            .add(
                                egui::Button::new(RichText::new("OK").color(Color32::WHITE))
                                    .fill(ACCENT_BLUE)
                                    .min_size(Vec2::new(72.0, 26.0)),
                            )
                            .clicked()
                        {
                            self.show_record_settings = false;
                        }
                    });
                });
            if !open {
                self.show_record_settings = false;
            }
        }

        // 5. Auto-Stopp Timer Modal
        if self.show_timer_modal {
            let mut open = self.show_timer_modal;
            egui::Window::new("Aufnahme-Timer (Auto-Stopp)")
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .default_width(300.0)
                .show(ctx, |ui| {
                    ui.checkbox(&mut self.auto_stop_enabled, "Timer aktivieren");
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label("Stoppen nach (Sek.):");
                        ui.add(
                            egui::DragValue::new(&mut self.auto_stop_seconds)
                                .speed(5.0)
                                .range(5..=86_400),
                        );
                    });
                    ui.add_space(8.0);
                    if ui.button("OK").clicked() {
                        self.show_timer_modal = false;
                    }
                });
            if !open {
                self.show_timer_modal = false;
            }
        }
    }
}

impl eframe::App for ScreencraftApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.overlay_bridge.heartbeat();
        self.handle_overlay_events();
        self.poll_video_editor_async(ctx);
        self.sync_overlay_snapshot();
        self.sync_border_overlay();

        let wants_webcam_preview = !self.is_recording()
            && ((self.show_record_settings && self.settings_tab == SettingsTab::Webcam)
                || self.show_webcam_modal
                || (self.page == SidebarPage::Video && self.webcam_pip_enabled));
        if wants_webcam_preview {
            let cam = self.active_video_device();
            self.webcam_preview.ensure_device(cam.as_deref());
            if let Some((seq, rgba)) = self.webcam_preview.take_if_newer(self.webcam_texture_seq) {
                self.webcam_texture_seq = seq;
                let img = egui::ColorImage::from_rgba_unmultiplied([PREVIEW_W, PREVIEW_H], &rgba);
                match self.webcam_texture.as_mut() {
                    Some(tex) => tex.set(img, egui::TextureOptions::LINEAR),
                    None => {
                        self.webcam_texture = Some(ctx.load_texture(
                            "webcam_live_preview",
                            img,
                            egui::TextureOptions::LINEAR,
                        ));
                    }
                }
            }
            ctx.request_repaint_after(Duration::from_millis(55));
        } else if self.webcam_preview.is_active() || self.webcam_texture.is_some() {
            self.webcam_preview.stop();
            self.webcam_texture = None;
            self.webcam_texture_seq = 0;
        }

        if self.region_picker.is_some() {
            self.render_region_picker(ctx);
            return;
        }

        self.handle_shortcuts(ctx);

        if self.is_recording() {
            if self.auto_stop_enabled && self.session_elapsed().as_secs() >= self.auto_stop_seconds {
                self.toggle_recording();
            } else {
                ctx.request_repaint_after(Duration::from_millis(80));
            }
        } else {
            // Live-Audiopegel (Mikrofon & Lautsprecher) auch im Leerlauf flüssig aktualisieren
            ctx.request_repaint_after(Duration::from_millis(75));
        }

        self.render_header_bar(ctx);
        self.render_action_toolbar(ctx);
        self.render_monitor_strip(ctx);
        self.render_footer_bar(ctx);

        if self.body_collapsed {
            egui::CentralPanel::default()
                .frame(Frame::default().fill(BG_WINDOW).inner_margin(Margin::ZERO))
                .show(ctx, |_ui| {});
        } else {
            self.render_sidebar(ctx);

            egui::CentralPanel::default()
                .frame(
                    Frame::default()
                        .fill(BG_PANEL)
                        .inner_margin(Margin::same(12)),
                )
                .show(ctx, |ui| match self.page {
                    SidebarPage::Start => self.render_start_page(ui),
                    SidebarPage::Schnitt => self.render_video_editor_page(ui),
                    SidebarPage::Allgemein => self.render_general_page(ui),
                    SidebarPage::Video => self.render_video_page(ui),
                    SidebarPage::Bild => self.render_image_page(ui),
                    SidebarPage::Ueber => self.render_about_page(ui),
                });
        }

        self.render_modals(ctx);
    }
}

fn split_device_name(raw: &str) -> (&str, Option<&str>) {
    let trimmed = raw.trim();
    if let Some(open_idx) = trimmed.find(" (") {
        let primary = trimmed[..open_idx].trim();
        let rest = trimmed[open_idx + 2..].trim();
        let subtitle = rest.strip_suffix(')').unwrap_or(rest).trim();
        if !primary.is_empty() && !subtitle.is_empty() {
            return (primary, Some(subtitle));
        }
    }
    (trimmed, None)
}

fn draw_popup_section_header(ui: &mut egui::Ui, text: &str) {
    ui.horizontal(|ui| {
        ui.add_space(6.0);
        ui.label(
            RichText::new(text)
                .size(10.5)
                .strong()
                .color(Color32::from_rgb(132, 144, 162)),
        );
    });
}

fn draw_popup_divider(ui: &mut egui::Ui) {
    ui.add_space(3.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
    ui.painter().line_segment(
        [
            egui::pos2(rect.left() + 4.0, rect.center().y),
            egui::pos2(rect.right() - 4.0, rect.center().y),
        ],
        Stroke::new(1.0_f32, Color32::from_rgb(54, 62, 76)),
    );
    ui.add_space(3.0);
}

fn draw_popup_volume_card(
    ui: &mut egui::Ui,
    is_mic: bool,
    enabled: bool,
    volume_pct: &mut u32,
    live_level: f32,
    accent: Color32,
) {
    Frame::default()
        .fill(Color32::from_rgb(24, 29, 36))
        .stroke(Stroke::new(1.0_f32, Color32::from_rgb(50, 58, 70)))
        .corner_radius(CornerRadius::same(7))
        .inner_margin(Margin::symmetric(10, 9))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                let (ir, _) = ui.allocate_exact_size(Vec2::new(22.0, 20.0), Sense::hover());
                let icon_col = if enabled { accent } else { ICON_DIM };
                if is_mic {
                    draw_mic_icon(ui.painter(), ir.center(), icon_col);
                } else {
                    draw_speaker_icon(ui.painter(), ir.center(), icon_col);
                }
                ui.add_space(4.0);
                ui.label(
                    RichText::new(if is_mic {
                        "Mikrofon-Lautstärke"
                    } else {
                        "Lautsprecher-Pegel"
                    })
                    .size(12.5)
                    .strong()
                    .color(TEXT_PRIMARY),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    Frame::default()
                        .fill(Color32::from_rgb(40, 48, 60))
                        .corner_radius(CornerRadius::same(4))
                        .inner_margin(Margin::symmetric(7, 2))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(format!("{}%", *volume_pct))
                                    .size(11.5)
                                    .strong()
                                    .color(if enabled { Color32::WHITE } else { TEXT_MUTED }),
                            );
                        });
                });
            });

            ui.add_space(6.0);
            ui.scope(|ui| {
                ui.spacing_mut().slider_width = (ui.available_width() - 4.0).max(160.0);
                ui.visuals_mut().selection.bg_fill = accent;
                ui.add(egui::Slider::new(volume_pct, 0..=200).show_value(false));
            });

            ui.add_space(5.0);
            let bar_w = ui.available_width();
            let (bar_rect, _) = ui.allocate_exact_size(Vec2::new(bar_w, 4.0), Sense::hover());
            ui.painter().rect_filled(
                bar_rect,
                CornerRadius::same(2),
                Color32::from_rgb(38, 44, 54),
            );
            let scaled = if enabled {
                (live_level * (*volume_pct as f32 / 100.0)).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let fill_w = bar_rect.width() * scaled;
            if fill_w > 1.0 {
                let fill_col = if scaled > 0.85 { REC_RED } else { accent };
                ui.painter().rect_filled(
                    egui::Rect::from_min_size(bar_rect.min, Vec2::new(fill_w, bar_rect.height())),
                    CornerRadius::same(2),
                    fill_col,
                );
            }
        });
}

fn draw_popup_device_row(
    ui: &mut egui::Ui,
    id_salt: impl std::hash::Hash,
    title: &str,
    subtitle: Option<&str>,
    selected: bool,
    accent: Color32,
) -> bool {
    let row_id = ui.make_persistent_id(id_salt);
    let mut prepared = Frame::default()
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(10, 7))
        .begin(ui);

    {
        let ui = &mut prepared.content_ui;
        ui.set_min_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let (chk_rect, _) = ui.allocate_exact_size(Vec2::new(16.0, 18.0), Sense::hover());
            if selected {
                draw_checkmark_icon(ui.painter(), chk_rect.center(), 10.5, accent);
            }

            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 1.5;
                ui.add(
                    egui::Label::new(
                        RichText::new(title)
                            .size(13.0)
                            .strong()
                            .color(if selected { Color32::WHITE } else { TEXT_PRIMARY }),
                    )
                    .selectable(false)
                    .wrap(),
                );
                if let Some(sub) = subtitle {
                    ui.add(
                        egui::Label::new(
                            RichText::new(sub)
                                .size(11.0)
                                .color(if selected {
                                    Color32::from_rgb(192, 204, 222)
                                } else {
                                    TEXT_MUTED
                                }),
                        )
                        .selectable(false)
                        .wrap(),
                    );
                }
            });
        });
    }

    let resp = prepared.allocate_space(ui);
    let interact = ui.interact(resp.rect, row_id, Sense::click());
    if interact.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }

    if selected {
        prepared.frame.fill = Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 36);
        prepared.frame.stroke = Stroke::new(
            1.0_f32,
            Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 120),
        );
    } else if interact.hovered() {
        prepared.frame.fill = Color32::from_rgb(47, 55, 68);
    }

    prepared.paint(ui);

    if selected {
        let pill = egui::Rect::from_min_max(
            egui::pos2(resp.rect.left() + 2.0, resp.rect.top() + 6.0),
            egui::pos2(resp.rect.left() + 5.0, resp.rect.bottom() - 6.0),
        );
        ui.painter().rect_filled(pill, CornerRadius::same(2), accent);
    }

    interact.clicked()
}

fn draw_popup_action_row(
    ui: &mut egui::Ui,
    id_salt: impl std::hash::Hash,
    is_mute: bool,
    label: &str,
    selected: bool,
    accent: Color32,
) -> bool {
    let row_id = ui.make_persistent_id(id_salt);
    let mut prepared = Frame::default()
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(10, 6))
        .begin(ui);

    {
        let ui = &mut prepared.content_ui;
        ui.set_min_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let (icon_rect, _) = ui.allocate_exact_size(Vec2::new(16.0, 16.0), Sense::hover());
            let icon_col = if selected {
                accent
            } else {
                TEXT_MUTED
            };
            if is_mute {
                draw_mute_circle_icon(ui.painter(), icon_rect.center(), icon_col);
            } else {
                draw_sliders_icon(ui.painter(), icon_rect.center(), icon_col);
            }
            ui.add(
                egui::Label::new(
                    RichText::new(label)
                        .size(12.5)
                        .color(if selected { Color32::WHITE } else { TEXT_PRIMARY }),
                )
                .selectable(false),
            );
        });
    }

    let resp = prepared.allocate_space(ui);
    let interact = ui.interact(resp.rect, row_id, Sense::click());
    if interact.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }

    if selected {
        prepared.frame.fill = Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 36);
        prepared.frame.stroke = Stroke::new(
            1.0_f32,
            Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 120),
        );
    } else if interact.hovered() {
        prepared.frame.fill = Color32::from_rgb(47, 55, 68);
    }

    prepared.paint(ui);
    interact.clicked()
}

fn draw_mini_level_bar(ui: &mut egui::Ui, level: f32, accent: Color32) {
    let w = ui.available_width().min(380.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 5.0), Sense::hover());
    ui.painter().rect_filled(
        rect,
        CornerRadius::same(2),
        Color32::from_rgb(24, 28, 34),
    );
    let clamped = level.clamp(0.0, 1.0);
    let fill_w = rect.width() * clamped;
    if fill_w > 1.0 {
        let col = if clamped > 0.85 { REC_RED } else { accent };
        ui.painter().rect_filled(
            egui::Rect::from_min_size(rect.min, Vec2::new(fill_w, rect.height())),
            CornerRadius::same(2),
            col,
        );
    }
}

fn draw_webcam_live_box(
    ui: &mut egui::Ui,
    texture: Option<&egui::TextureHandle>,
    error: Option<&str>,
    size: Vec2,
    has_device: bool,
) {
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().rect_filled(
        rect,
        CornerRadius::same(6),
        Color32::from_rgb(20, 24, 30),
    );

    if let Some(tex) = texture {
        let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
        ui.painter().image(tex.id(), rect, uv, Color32::WHITE);

        // Grünes LIVE-Badge oben links
        let badge = egui::Rect::from_min_size(
            egui::pos2(rect.left() + 8.0, rect.top() + 8.0),
            Vec2::new(50.0, 18.0),
        );
        ui.painter().rect_filled(
            badge,
            CornerRadius::same(4),
            Color32::from_rgba_unmultiplied(16, 20, 26, 210),
        );
        ui.painter().circle_filled(
            egui::pos2(badge.left() + 10.0, badge.center().y),
            3.5,
            STATUS_OK,
        );
        ui.painter().text(
            egui::pos2(badge.left() + 18.0, badge.center().y),
            Align2::LEFT_CENTER,
            "LIVE",
            FontId::proportional(10.5),
            Color32::WHITE,
        );
    } else if let Some(err) = error {
        ui.painter().text(
            egui::pos2(rect.center().x, rect.center().y - 10.0),
            Align2::CENTER_CENTER,
            "Webcam-Vorschau nicht verfügbar",
            FontId::proportional(12.5),
            STATUS_ERR,
        );
        let short_err = if err.chars().count() > 54 {
            format!("{}...", err.chars().take(54).collect::<String>())
        } else {
            err.to_string()
        };
        ui.painter().text(
            egui::pos2(rect.center().x, rect.center().y + 10.0),
            Align2::CENTER_CENTER,
            short_err,
            FontId::proportional(10.5),
            TEXT_MUTED,
        );
    } else {
        let msg = if has_device {
            "Kamera wird gestartet..."
        } else {
            "Keine Webcam erkannt"
        };
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            msg,
            FontId::proportional(12.5),
            TEXT_MUTED,
        );
    }

    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(6),
        Stroke::new(1.0_f32, BORDER_SUBTLE),
        egui::StrokeKind::Inside,
    );

    #[cfg(target_os = "windows")]
    if error.is_some() {
        ui.add_space(4.0);
        if ui.button("Windows Kamera-Datenschutz öffnen").clicked() {
            let _ = opener::open("ms-settings:privacy-webcam");
        }
    }
}

fn draw_status_row(ui: &mut egui::Ui, ok: bool, text: &str) {
    let col = if ok { STATUS_OK } else { STATUS_ERR };
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let (ir, _) = ui.allocate_exact_size(Vec2::new(14.0, 14.0), Sense::hover());
        if ok {
            draw_checkmark_icon(ui.painter(), ir.center(), 10.0, col);
        } else {
            draw_cross_icon(ui.painter(), ir.center(), 10.0, col);
        }
        ui.label(RichText::new(text).color(col));
    });
}

fn apply_dark_theme(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = BG_WINDOW;
    visuals.window_fill = Color32::from_rgb(33, 39, 48);
    visuals.window_stroke = Stroke::new(1.0_f32, Color32::from_rgb(66, 76, 92));
    visuals.window_corner_radius = CornerRadius::same(8);
    visuals.menu_corner_radius = CornerRadius::same(8);
    visuals.extreme_bg_color = Color32::from_rgb(22, 25, 30);
    visuals.widgets.noninteractive.bg_fill = BG_CARD;
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.inactive.bg_fill = Color32::from_rgb(50, 56, 66);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.hovered.bg_fill = BG_HOVER;
    visuals.widgets.active.bg_fill = ACCENT_BLUE;
    visuals.selection.bg_fill = ACCENT_BLUE_DARK;
    ctx.set_visuals(visuals);
}

fn draw_waveform_bars(
    painter: &egui::Painter,
    rect: egui::Rect,
    bins: &[f32],
    color: Color32,
) {
    if bins.is_empty() || rect.width() <= 2.0 {
        return;
    }
    let mid_y = rect.center().y;
    let max_half = (rect.height() * 0.44).max(2.0);
    let step = rect.width() / bins.len() as f32;
    let bar_w = (step * 0.72).clamp(1.0, 4.0);
    for (i, &v) in bins.iter().enumerate() {
        let h = (v * max_half).max(1.0);
        let cx = rect.left() + (i as f32 + 0.5) * step;
        let bar = egui::Rect::from_min_max(
            egui::pos2(cx - bar_w * 0.5, mid_y - h),
            egui::pos2(cx + bar_w * 0.5, mid_y + h),
        );
        painter.rect_filled(bar, CornerRadius::same(1), color);
    }
}

fn format_sec_short(sec: f64) -> String {
    let clamped = sec.max(0.0);
    let mins = (clamped / 60.0).floor() as u64;
    let rem = clamped - (mins as f64 * 60.0);
    format!("{mins:02}:{rem:04.1}")
}

fn format_duration(d: Duration) -> String {
    let total = d.as_secs();
    let h = total / 3600;
    let m = (total % 3600) / 60;
    let s = total % 60;
    format!("{h:02}:{m:02}:{s:02}")
}

fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let b = bytes as f64;
    if b < KB {
        format!("{bytes}B")
    } else if b < MB {
        format!("{:.1}KB", b / KB)
    } else if b < GB {
        format!("{:.1}MB", b / MB)
    } else {
        format!("{:.2}GB", b / GB)
    }
}

fn display_name(path: &Path) -> &str {
    path.file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("Datei")
}

fn main() -> eframe::Result {
    let icon_bytes = include_bytes!("../assets/icon_64.rgba").to_vec();
    let options = eframe::NativeOptions {
        renderer: eframe::Renderer::Wgpu,
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([860.0, 640.0])
            .with_min_inner_size([720.0, 520.0])
            .with_icon(Arc::new(egui::IconData {
                rgba: icon_bytes,
                width: 64,
                height: 64,
            }))
            .with_title("Screencraft"),
        ..Default::default()
    };

    eframe::run_native(
        "Screencraft",
        options,
        Box::new(|cc| Ok(Box::new(ScreencraftApp::new(cc)))),
    )
}
