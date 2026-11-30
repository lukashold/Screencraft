#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod recorder;

use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, FontId, Frame, Layout, Margin, RichText,
    ScrollArea, Sense, Stroke, Vec2,
};
use recorder::{
    detect_monitors, ffmpeg_available, lossless_trim_video, start_recording, take_screenshot,
    MonitorInfo, RecordConfig, RecordingSession, ShotFormat, VideoCodec,
};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

// Bandicam-inspiriertes Farbschema
const BG_WINDOW: Color32 = Color32::from_rgb(30, 34, 40);
const BG_HEADER: Color32 = Color32::from_rgb(24, 28, 34);
const BG_TOOLBAR: Color32 = Color32::from_rgb(41, 47, 56);
const BG_SIDEBAR: Color32 = Color32::from_rgb(44, 50, 60);
const BG_PANEL: Color32 = Color32::from_rgb(33, 37, 44);
const BG_CARD: Color32 = Color32::from_rgb(40, 46, 55);
const BG_HOVER: Color32 = Color32::from_rgb(54, 62, 74);
const ACCENT_BLUE: Color32 = Color32::from_rgb(56, 128, 224);
const ACCENT_BLUE_DARK: Color32 = Color32::from_rgb(38, 92, 168);
const REC_RED: Color32 = Color32::from_rgb(220, 45, 40);
const REC_RED_ACTIVE: Color32 = Color32::from_rgb(185, 32, 28);
const PAUSE_AMBER: Color32 = Color32::from_rgb(230, 155, 35);
const TEXT_PRIMARY: Color32 = Color32::from_rgb(235, 240, 246);
const TEXT_MUTED: Color32 = Color32::from_rgb(154, 164, 178);
const BORDER_SUBTLE: Color32 = Color32::from_rgb(60, 68, 80);
const STATUS_OK: Color32 = Color32::from_rgb(92, 204, 122);
const STATUS_ERR: Color32 = Color32::from_rgb(242, 102, 102);

#[derive(Clone, Copy, PartialEq, Eq)]
enum SidebarPage {
    Start,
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

struct TrimModalState {
    open: bool,
    target_path: Option<PathBuf>,
    start_sec: f64,
    end_sec: f64,
}

struct ScreencraftApp {
    page: SidebarPage,
    start_tab: StartTab,
    monitors: Vec<MonitorInfo>,
    selected_monitor: usize,
    output_dir: PathBuf,
    fps: u32,
    crf: u32,
    codec: VideoCodec,
    shot_format: ShotFormat,
    ffmpeg_ok: bool,
    session: Option<RecordingSession>,
    entries: Vec<MediaEntry>,
    selected_entry: Option<usize>,
    status: StatusMessage,
    trim_modal: TrimModalState,
}

impl ScreencraftApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        apply_dark_theme(&cc.egui_ctx);

        let default_dir = dirs::document_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("Screencraft");
        let _ = std::fs::create_dir_all(&default_dir);

        let monitors = detect_monitors();
        let ffmpeg_ok = ffmpeg_available();
        let status = if ffmpeg_ok {
            StatusMessage {
                text: "Bereit für kompakte Aufnahmen mit H.265 / HEVC & AV1.".into(),
                is_error: false,
            }
        } else {
            StatusMessage {
                text: "FFmpeg nicht gefunden! Installation: winget install Gyan.FFmpeg".into(),
                is_error: true,
            }
        };

        let mut app = Self {
            page: SidebarPage::Start,
            start_tab: StartTab::Videos,
            monitors,
            selected_monitor: 0,
            output_dir: default_dir,
            fps: 30,
            crf: 26,
            codec: VideoCodec::HevcCpu,
            shot_format: ShotFormat::WebP,
            ffmpeg_ok,
            session: None,
            entries: Vec::new(),
            selected_entry: None,
            status,
            trim_modal: TrimModalState {
                open: false,
                target_path: None,
                start_sec: 0.0,
                end_sec: 10.0,
            },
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

    fn refresh_monitors(&mut self) {
        self.monitors = detect_monitors();
        if self.selected_monitor >= self.monitors.len() {
            self.selected_monitor = 0;
        }
        self.ffmpeg_ok = ffmpeg_available();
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
        list.sort_by(|a, b| b.modified.cmp(&a.modified));
        self.entries = list;
        if let Some(sel) = self.selected_entry {
            if sel >= self.entries.len() {
                self.selected_entry = None;
            }
        }
    }

    fn toggle_recording(&mut self) {
        if let Some(session) = self.session.take() {
            match session.stop() {
                Ok(path) => {
                    self.start_tab = StartTab::Videos;
                    self.refresh_entries();
                    if let Some(idx) = self.entries.iter().position(|e| e.path == path) {
                        self.selected_entry = Some(idx);
                    }
                    let name = path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("Video");
                    self.set_status(format!("Aufnahme gespeichert: {name}"), false);
                }
                Err(err) => {
                    self.set_status(err, true);
                }
            }
            return;
        }

        let config = RecordConfig {
            monitor_index: self.selected_monitor,
            output_dir: self.output_dir.clone(),
            fps: self.fps,
            crf: self.crf,
            codec: self.codec,
        };

        match start_recording(config) {
            Ok(session) => {
                self.set_status(
                    format!(
                        "Aufnahme läuft ({}, {} FPS, CRF {})...",
                        self.codec.short_label(),
                        self.fps,
                        self.crf
                    ),
                    false,
                );
                self.session = Some(session);
            }
            Err(err) => {
                self.set_status(err, true);
            }
        }
    }

    fn capture_screenshot(&mut self) {
        match take_screenshot(self.selected_monitor, &self.output_dir, self.shot_format) {
            Ok(path) => {
                self.start_tab = StartTab::Bilder;
                self.refresh_entries();
                if let Some(idx) = self.entries.iter().position(|e| e.path == path) {
                    self.selected_entry = Some(idx);
                }
                let name = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("Screenshot");
                self.set_status(format!("Screenshot gespeichert: {name}"), false);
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
        let target = path_override.or_else(|| self.selected_entry_path());
        self.trim_modal.target_path = target;
        self.trim_modal.open = true;
    }

    fn render_header_bar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("header_bar")
            .frame(
                Frame::default()
                    .fill(BG_HEADER)
                    .inner_margin(Margin::symmetric(12, 6)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("SCREEN")
                            .size(16.0)
                            .strong()
                            .color(TEXT_PRIMARY),
                    );
                    ui.add_space(-4.0);
                    ui.label(
                        RichText::new("CRAFT")
                            .size(16.0)
                            .strong()
                            .color(ACCENT_BLUE),
                    );
                    ui.add_space(6.0);
                    Frame::default()
                        .fill(Color32::from_rgb(38, 44, 54))
                        .corner_radius(CornerRadius::same(3))
                        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                        .inner_margin(Margin::symmetric(6, 2))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new("RUST • OPEN SOURCE")
                                    .size(10.0)
                                    .color(TEXT_MUTED),
                            );
                        });

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .button(RichText::new("?").color(TEXT_PRIMARY))
                            .on_hover_text("Über Screencraft")
                            .clicked()
                        {
                            self.page = SidebarPage::Ueber;
                        }
                        if ui
                            .button(RichText::new("↻").color(TEXT_PRIMARY))
                            .on_hover_text("Monitore & FFmpeg neu prüfen")
                            .clicked()
                        {
                            self.refresh_monitors();
                            self.refresh_entries();
                            self.set_status("Monitore und Dateiliste aktualisiert.", false);
                        }
                        if ui
                            .button(RichText::new("📁 Ordner").color(TEXT_PRIMARY))
                            .on_hover_text("Ausgabeordner öffnen")
                            .clicked()
                        {
                            self.open_output_dir();
                        }
                    });
                });
            });
    }

    fn render_action_toolbar(&mut self, ctx: &egui::Context) {
        let is_recording = self.session.is_some();
        let is_paused = self.session.as_ref().is_some_and(|s| s.is_paused());
        let elapsed = self
            .session
            .as_ref()
            .map(|s| s.elapsed())
            .unwrap_or(Duration::ZERO);

        egui::TopBottomPanel::top("action_toolbar")
            .frame(
                Frame::default()
                    .fill(BG_TOOLBAR)
                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                    .inner_margin(Margin::symmetric(10, 8)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    // Links: Bandicam-ähnlicher Modus-Block (Bildschirmaufnahme aktiv)
                    let mode_box = Frame::default()
                        .fill(ACCENT_BLUE)
                        .corner_radius(CornerRadius::same(4))
                        .inner_margin(Margin::symmetric(12, 10));
                    mode_box.show(ui, |ui| {
                        ui.vertical_centered(|ui| {
                            ui.label(
                                RichText::new("🖥 Bildschirm")
                                    .size(13.0)
                                    .strong()
                                    .color(Color32::WHITE),
                            );
                        });
                    });

                    ui.add_space(6.0);

                    // Schnell-Info: Codec & FPS
                    ui.vertical(|ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("Codec:").size(11.0).color(TEXT_MUTED));
                            ui.label(
                                RichText::new(self.codec.short_label())
                                    .size(11.5)
                                    .strong()
                                    .color(TEXT_PRIMARY),
                            );
                        });
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("Qualität:").size(11.0).color(TEXT_MUTED));
                            ui.label(
                                RichText::new(format!("{} FPS • CRF {}", self.fps, self.crf))
                                    .size(11.5)
                                    .color(TEXT_PRIMARY),
                            );
                        });
                        if is_recording {
                            let timer_color = if is_paused { PAUSE_AMBER } else { REC_RED };
                            let state_label = if is_paused { "PAUSIERT" } else { "REC" };
                            ui.label(
                                RichText::new(format!(
                                    "● {}  {}",
                                    state_label,
                                    format_duration(elapsed)
                                ))
                                .size(12.0)
                                .strong()
                                .color(timer_color),
                            );
                        } else {
                            let ff_text = if self.ffmpeg_ok {
                                "FFmpeg bereit"
                            } else {
                                "FFmpeg fehlt"
                            };
                            let ff_col = if self.ffmpeg_ok {
                                STATUS_OK
                            } else {
                                STATUS_ERR
                            };
                            ui.label(RichText::new(ff_text).size(11.0).color(ff_col));
                        }
                    });

                    // Rechts: Pause, großer runder REC-Button, Screenshot-Button
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let shot_btn = egui::Button::new(
                            RichText::new("📷").size(18.0).color(TEXT_PRIMARY),
                        )
                        .min_size(Vec2::new(40.0, 40.0))
                        .corner_radius(CornerRadius::same(4));
                        if ui
                            .add(shot_btn)
                            .on_hover_text("Screenshot aufnehmen")
                            .clicked()
                        {
                            self.capture_screenshot();
                        }

                        ui.add_space(6.0);

                        // Großer roter REC / STOP Kreis
                        let (rec_rect, rec_resp) =
                            ui.allocate_exact_size(Vec2::new(54.0, 54.0), Sense::click());
                        let center = rec_rect.center();
                        let base_col = if is_recording {
                            REC_RED_ACTIVE
                        } else {
                            REC_RED
                        };
                        let fill = if rec_resp.hovered() {
                            base_col.gamma_multiply(1.12)
                        } else {
                            base_col
                        };
                        ui.painter().circle_filled(center, 25.0, fill);
                        ui.painter().circle_stroke(
                            center,
                            25.0,
                            Stroke::new(2.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 65)),
                        );
                        if is_recording {
                            let sq = egui::Rect::from_center_size(center, Vec2::splat(16.0));
                            ui.painter()
                                .rect_filled(sq, CornerRadius::same(2), Color32::WHITE);
                        } else {
                            ui.painter().text(
                                center,
                                Align2::CENTER_CENTER,
                                "REC",
                                FontId::proportional(15.0),
                                Color32::WHITE,
                            );
                        }
                        let rec_clicked = rec_resp
                            .on_hover_text(if is_recording {
                                "Aufnahme stoppen"
                            } else {
                                "Aufnahme starten"
                            })
                            .clicked();
                        if rec_clicked {
                            self.toggle_recording();
                        }

                        ui.add_space(6.0);

                        let pause_col = if is_paused {
                            PAUSE_AMBER
                        } else if is_recording {
                            TEXT_PRIMARY
                        } else {
                            TEXT_MUTED
                        };
                        let pause_btn = egui::Button::new(
                            RichText::new("⏸").size(18.0).color(pause_col),
                        )
                        .min_size(Vec2::new(38.0, 40.0))
                        .corner_radius(CornerRadius::same(4));
                        if ui
                            .add_enabled(is_recording, pause_btn)
                            .on_hover_text("Aufnahme pausieren / fortsetzen")
                            .clicked()
                        {
                            if let Some(session) = self.session.as_mut() {
                                session.toggle_pause();
                            }
                        }
                    });
                });
            });
    }

    fn render_monitor_strip(&mut self, ctx: &egui::Context) {
        let is_recording = self.session.is_some();
        egui::TopBottomPanel::top("monitor_strip")
            .frame(
                Frame::default()
                    .fill(Color32::from_rgb(35, 40, 48))
                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                    .inner_margin(Margin::symmetric(10, 5)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("⛶").size(14.0).color(TEXT_MUTED));
                    let current_text = self
                        .monitors
                        .get(self.selected_monitor)
                        .map(|m| m.banner_text.as_str())
                        .unwrap_or("Bildschirm 1");

                    ui.add_enabled_ui(!is_recording, |ui| {
                        egui::ComboBox::from_id_salt("monitor_selector")
                            .selected_text(RichText::new(current_text).size(12.0))
                            .width(360.0)
                            .show_ui(ui, |ui| {
                                for m in &self.monitors {
                                    ui.selectable_value(
                                        &mut self.selected_monitor,
                                        m.index,
                                        &m.banner_text,
                                    );
                                }
                            });
                    });

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .selectable_label(self.page == SidebarPage::Bild, "🖼")
                            .on_hover_text("Bildeinstellungen")
                            .clicked()
                        {
                            self.page = SidebarPage::Bild;
                        }
                        if ui
                            .selectable_label(self.page == SidebarPage::Video, "🎬")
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
            .exact_width(176.0)
            .frame(
                Frame::default()
                    .fill(BG_SIDEBAR)
                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                    .inner_margin(Margin::symmetric(8, 12)),
            )
            .show(ctx, |ui| {
                let nav_items = [
                    (SidebarPage::Start, "🏠  Start"),
                    (SidebarPage::Allgemein, "⚙  Allgemein"),
                    (SidebarPage::Video, "🎬  Video"),
                    (SidebarPage::Bild, "🖼  Bild"),
                    (SidebarPage::Ueber, "ℹ  Über Screencraft"),
                ];

                for (target, label) in nav_items {
                    let active = self.page == target;
                    let fill = if active {
                        ACCENT_BLUE_DARK
                    } else {
                        Color32::TRANSPARENT
                    };
                    let text_col = if active { Color32::WHITE } else { TEXT_PRIMARY };
                    let btn = egui::Button::new(
                        RichText::new(label).size(13.5).color(text_col),
                    )
                    .fill(fill)
                    .min_size(Vec2::new(160.0, 34.0))
                    .corner_radius(CornerRadius::same(4));

                    if ui.add(btn).clicked() {
                        self.page = target;
                    }
                    ui.add_space(4.0);
                }

                ui.with_layout(Layout::bottom_up(Align::Center), |ui| {
                    ui.add_space(4.0);
                    let cut_btn = egui::Button::new(
                        RichText::new("SCREENCUT  >>>")
                            .size(12.5)
                            .strong()
                            .color(TEXT_PRIMARY),
                    )
                    .fill(Color32::from_rgb(32, 36, 44))
                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                    .min_size(Vec2::new(158.0, 32.0))
                    .corner_radius(CornerRadius::same(4));

                    if ui
                        .add(cut_btn)
                        .on_hover_text("Verlustfreier Videoschnitt (FFmpeg -c copy)")
                        .clicked()
                    {
                        self.open_trim_modal(None);
                    }
                });
            });
    }

    fn render_start_page(&mut self, ui: &mut egui::Ui) {
        // Sub-Tabs: Aufnahme | Videos | Bilder | Audios
        ui.horizontal(|ui| {
            let tabs = [
                (StartTab::Aufnahme, "Aufnahme"),
                (StartTab::Videos, "Videos"),
                (StartTab::Bilder, "Bilder"),
                (StartTab::Audios, "Audios"),
            ];
            for (i, (tab, title)) in tabs.into_iter().enumerate() {
                if i > 0 {
                    ui.label(RichText::new("|").color(BORDER_SUBTLE));
                }
                let selected = self.start_tab == tab;
                let text = if selected {
                    RichText::new(title).size(13.5).strong().color(Color32::WHITE)
                } else {
                    RichText::new(title).size(13.5).color(TEXT_MUTED)
                };
                if ui.selectable_label(selected, text).clicked() {
                    self.start_tab = tab;
                    self.selected_entry = None;
                    self.refresh_entries();
                }
            }
        });

        ui.add_space(8.0);

        // Pfadzeile wie bei Bandicam
        Frame::default()
            .fill(BG_CARD)
            .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
            .corner_radius(CornerRadius::same(3))
            .inner_margin(Margin::symmetric(8, 5))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let path_str = self.output_dir.to_string_lossy().to_string();
                    ui.label(RichText::new(path_str).size(12.0).color(TEXT_MUTED));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .small_button("📂")
                            .on_hover_text("Ausgabeordner ändern")
                            .clicked()
                        {
                            self.choose_output_dir();
                        }
                        if ui
                            .small_button("↗")
                            .on_hover_text("Ordner im Explorer öffnen")
                            .clicked()
                        {
                            self.open_output_dir();
                        }
                    });
                });
            });

        ui.add_space(8.0);

        if self.start_tab == StartTab::Aufnahme {
            self.render_live_capture_tab(ui);
        } else {
            self.render_media_list_tab(ui);
        }
    }

    fn render_live_capture_tab(&mut self, ui: &mut egui::Ui) {
        let is_recording = self.session.is_some();
        let is_paused = self.session.as_ref().is_some_and(|s| s.is_paused());
        let elapsed = self
            .session
            .as_ref()
            .map(|s| s.elapsed())
            .unwrap_or(Duration::ZERO);

        Frame::default()
            .fill(BG_CARD)
            .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
            .corner_radius(CornerRadius::same(6))
            .inner_margin(Margin::same(16))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.heading(RichText::new("Live-Aufnahmestatus").color(TEXT_PRIMARY));
                ui.add_space(10.0);

                let monitor_text = self
                    .monitors
                    .get(self.selected_monitor)
                    .map(|m| m.banner_text.as_str())
                    .unwrap_or("Standard-Bildschirm");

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

                        ui.label(RichText::new("Monitor:").color(TEXT_MUTED));
                        ui.label(RichText::new(monitor_text).color(TEXT_PRIMARY));
                        ui.end_row();

                        ui.label(RichText::new("Codec:").color(TEXT_MUTED));
                        ui.label(RichText::new(self.codec.label()).color(TEXT_PRIMARY));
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
                            egui::Button::new(RichText::new(rec_label).strong().color(Color32::WHITE))
                                .fill(rec_fill)
                                .min_size(Vec2::new(160.0, 34.0)),
                        )
                        .clicked()
                    {
                        self.toggle_recording();
                    }

                    if is_recording {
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
                            if let Some(session) = self.session.as_mut() {
                                session.toggle_pause();
                            }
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
        let list_height = (ui.available_height() - 78.0).max(120.0);

        Frame::default()
            .fill(Color32::from_rgb(26, 30, 36))
            .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
            .corner_radius(CornerRadius::same(3))
            .inner_margin(Margin::same(4))
            .show(ui, |ui| {
                ScrollArea::vertical()
                    .id_salt("media_list_scroll")
                    .max_height(list_height)
                    .min_scrolled_height(list_height)
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        if self.entries.is_empty() {
                            ui.add_space(24.0);
                            ui.vertical_centered(|ui| {
                                ui.label(
                                    RichText::new("Noch keine Dateien in dieser Kategorie.")
                                        .color(TEXT_MUTED),
                                );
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
                                Vec2::new(ui.available_width(), 26.0),
                                Sense::click(),
                            );
                            let final_bg = if !selected && resp.hovered() {
                                BG_HOVER
                            } else {
                                row_bg
                            };
                            ui.painter().rect_filled(rect, CornerRadius::same(2), final_bg);

                            ui.painter().text(
                                egui::pos2(rect.left() + 8.0, rect.center().y),
                                Align2::LEFT_CENTER,
                                &name,
                                FontId::proportional(13.0),
                                TEXT_PRIMARY,
                            );
                            ui.painter().text(
                                egui::pos2(rect.right() - 8.0, rect.center().y),
                                Align2::RIGHT_CENTER,
                                &size_text,
                                FontId::proportional(12.0),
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
            });

        ui.add_space(6.0);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(RichText::new("☰ sortiert nach Datum").size(11.5).color(TEXT_MUTED));
        });

        ui.add_space(4.0);
        let has_sel = self.selected_entry_path().is_some();
        let is_video = self
            .selected_entry_path()
            .and_then(|p| p.extension().and_then(|e| e.to_str()).map(|s| s.to_ascii_lowercase()))
            .is_some_and(|e| matches!(e.as_str(), "mp4" | "mkv" | "webm" | "mov" | "avi"));

        ui.columns(4, |cols| {
            if cols[0]
                .add_enabled(
                    has_sel,
                    egui::Button::new("Abspielen").min_size(Vec2::new(cols[0].available_width(), 30.0)),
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
                    egui::Button::new("Bearbeiten").min_size(Vec2::new(cols[1].available_width(), 30.0)),
                )
                .on_hover_text("Verlustfreier Schnitt mit Screencut")
                .clicked()
            {
                self.open_trim_modal(None);
            }

            if cols[2]
                .add(
                    egui::Button::new("Ordner öffnen")
                        .min_size(Vec2::new(cols[2].available_width(), 30.0)),
                )
                .clicked()
            {
                self.open_output_dir();
            }

            if cols[3]
                .add_enabled(
                    has_sel,
                    egui::Button::new("Löschen").min_size(Vec2::new(cols[3].available_width(), 30.0)),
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
        ui.heading(RichText::new("Allgemeine Einstellungen").color(TEXT_PRIMARY));
        ui.add_space(10.0);

        Frame::default()
            .fill(BG_CARD)
            .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
            .corner_radius(CornerRadius::same(6))
            .inner_margin(Margin::same(14))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.label(RichText::new("Ausgabeordner").strong().color(TEXT_PRIMARY));
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(self.output_dir.to_string_lossy().to_string())
                            .color(TEXT_MUTED),
                    );
                });
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button("Ordner wählen...").clicked() {
                        self.choose_output_dir();
                    }
                    if ui.button("Im Explorer öffnen").clicked() {
                        self.open_output_dir();
                    }
                });
            });

        ui.add_space(10.0);
        Frame::default()
            .fill(BG_CARD)
            .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
            .corner_radius(CornerRadius::same(6))
            .inner_margin(Margin::same(14))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.label(RichText::new("FFmpeg-Status").strong().color(TEXT_PRIMARY));
                ui.add_space(4.0);
                if self.ffmpeg_ok {
                    ui.label(
                        RichText::new("✓ FFmpeg ist im PATH verfügbar.")
                            .color(STATUS_OK),
                    );
                } else {
                    ui.label(
                        RichText::new("✗ FFmpeg nicht gefunden. Installiere es z. B. über:")
                            .color(STATUS_ERR),
                    );
                    ui.monospace("winget install Gyan.FFmpeg");
                }
                ui.add_space(8.0);
                if ui.button("Erneut prüfen").clicked() {
                    self.refresh_monitors();
                }
            });
    }

    fn render_video_page(&mut self, ui: &mut egui::Ui) {
        let locked = self.session.is_some();
        ui.heading(RichText::new("Video & Kompression").color(TEXT_PRIMARY));
        ui.add_space(10.0);

        ui.add_enabled_ui(!locked, |ui| {
            Frame::default()
                .fill(BG_CARD)
                .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                .corner_radius(CornerRadius::same(6))
                .inner_margin(Margin::same(14))
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.label(RichText::new("Video-Codec").strong().color(TEXT_PRIMARY));
                    ui.add_space(6.0);
                    for codec in VideoCodec::ALL {
                        ui.radio_value(&mut self.codec, codec, codec.label());
                    }
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new("Tipp: H.265 (HEVC) und AV1 erzeugen deutlich kleinere MP4-Dateien als H.264 bei gleicher Schärfe.")
                            .size(11.5)
                            .color(TEXT_MUTED),
                    );
                });

            ui.add_space(10.0);

            Frame::default()
                .fill(BG_CARD)
                .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                .corner_radius(CornerRadius::same(6))
                .inner_margin(Margin::same(14))
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.label(RichText::new("Bildrate (FPS) & Qualität (CRF)").strong().color(TEXT_PRIMARY));
                    ui.add_space(8.0);

                    ui.horizontal(|ui| {
                        ui.label("FPS:");
                        for preset_fps in [15, 24, 30, 60] {
                            ui.selectable_value(&mut self.fps, preset_fps, format!("{preset_fps}"));
                        }
                    });
                    ui.add(egui::Slider::new(&mut self.fps, 10..=60).text("Bilder/Sekunde"));

                    ui.add_space(8.0);
                    ui.add(egui::Slider::new(&mut self.crf, 18..=36).text("CRF (Kompression)"));
                    ui.label(
                        RichText::new("Niedriger = höhere Qualität / größere Datei • Höher = stärkere Kompression (24–28 empfohlen)")
                            .size(11.5)
                            .color(TEXT_MUTED),
                    );
                });
        });

        if locked {
            ui.add_space(8.0);
            ui.label(
                RichText::new("Hinweis: Während einer laufenden Aufnahme sind Videoeinstellungen gesperrt.")
                    .color(PAUSE_AMBER),
            );
        }
    }

    fn render_image_page(&mut self, ui: &mut egui::Ui) {
        ui.heading(RichText::new("Bildschirmfoto (Screenshot)").color(TEXT_PRIMARY));
        ui.add_space(10.0);

        Frame::default()
            .fill(BG_CARD)
            .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
            .corner_radius(CornerRadius::same(6))
            .inner_margin(Margin::same(14))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.label(RichText::new("Dateiformat").strong().color(TEXT_PRIMARY));
                ui.add_space(6.0);
                for fmt in ShotFormat::ALL {
                    ui.radio_value(&mut self.shot_format, fmt, fmt.label());
                }
                ui.add_space(12.0);
                if ui.button("📷 Jetzt Screenshot aufnehmen").clicked() {
                    self.capture_screenshot();
                }
            });
    }

    fn render_about_page(&self, ui: &mut egui::Ui) {
        ui.heading(RichText::new("Über Screencraft").color(TEXT_PRIMARY));
        ui.add_space(10.0);

        Frame::default()
            .fill(BG_CARD)
            .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
            .corner_radius(CornerRadius::same(6))
            .inner_margin(Margin::same(16))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.label(
                    RichText::new("Screencraft v0.1.0")
                        .size(18.0)
                        .strong()
                        .color(ACCENT_BLUE),
                );
                ui.add_space(4.0);
                ui.label("Schlanker Open-Source Screen-Recorder in Rust mit HEVC/H.265, NVENC & AV1 Kompression.");
                ui.add_space(8.0);
                ui.label(RichText::new("Lizenz: MIT").color(TEXT_MUTED));
                ui.label(RichText::new("Capture: xcap • UI: eframe/egui • Encoding: FFmpeg").color(TEXT_MUTED));
            });
    }

    fn render_trim_modal(&mut self, ctx: &egui::Context) {
        if !self.trim_modal.open {
            return;
        }
        let mut open = self.trim_modal.open;
        let mut execute_trim = false;
        let mut pick_file = false;

        egui::Window::new("Screencut – Verlustfreier Schnitt")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(390.0)
            .show(ctx, |ui| {
                ui.label(
                    RichText::new("Schneidet MP4-Aufnahmen verlustfrei per FFmpeg (-c copy).")
                        .size(12.0)
                        .color(TEXT_MUTED),
                );
                ui.add_space(8.0);

                let file_text = self
                    .trim_modal
                    .target_path
                    .as_ref()
                    .map(|p| p.to_string_lossy().to_string())
                    .unwrap_or_else(|| "Keine Videodatei gewählt".into());

                ui.horizontal(|ui| {
                    ui.label(RichText::new(file_text).size(12.0));
                    if ui.button("Datei wählen...").clicked() {
                        pick_file = true;
                    }
                });

                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.label("Start (Sek.):");
                    ui.add(
                        egui::DragValue::new(&mut self.trim_modal.start_sec)
                            .speed(0.2)
                            .range(0.0..=86_400.0),
                    );
                    ui.add_space(12.0);
                    ui.label("Ende (Sek.):");
                    ui.add(
                        egui::DragValue::new(&mut self.trim_modal.end_sec)
                            .speed(0.2)
                            .range(0.1..=86_400.0),
                    );
                });

                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    let can_run = self.trim_modal.target_path.is_some();
                    if ui
                        .add_enabled(can_run, egui::Button::new("✂ Verlustfrei schneiden"))
                        .clicked()
                    {
                        execute_trim = true;
                    }
                    if ui.button("Schließen").clicked() {
                        self.trim_modal.open = false;
                    }
                });
            });

        if !open {
            self.trim_modal.open = false;
        }

        if pick_file {
            if let Some(path) = rfd::FileDialog::new()
                .set_directory(&self.output_dir)
                .add_filter("Video", &["mp4", "mkv", "webm", "mov"])
                .pick_file()
            {
                self.trim_modal.target_path = Some(path);
            }
        }

        if execute_trim {
            if let Some(path) = self.trim_modal.target_path.clone() {
                match lossless_trim_video(
                    &path,
                    self.trim_modal.start_sec,
                    self.trim_modal.end_sec,
                ) {
                    Ok(out) => {
                        self.refresh_entries();
                        self.trim_modal.open = false;
                        self.set_status(
                            format!("Geschnitten gespeichert: {}", display_name(&out)),
                            false,
                        );
                    }
                    Err(err) => self.set_status(err, true),
                }
            }
        }
    }
}

impl eframe::App for ScreencraftApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if self.session.is_some() {
            ctx.request_repaint_after(Duration::from_millis(100));
        }

        self.render_header_bar(ctx);
        self.render_action_toolbar(ctx);
        self.render_monitor_strip(ctx);
        self.render_footer_bar(ctx);
        self.render_sidebar(ctx);

        egui::CentralPanel::default()
            .frame(
                Frame::default()
                    .fill(BG_PANEL)
                    .inner_margin(Margin::same(14)),
            )
            .show(ctx, |ui| match self.page {
                SidebarPage::Start => self.render_start_page(ui),
                SidebarPage::Allgemein => self.render_general_page(ui),
                SidebarPage::Video => self.render_video_page(ui),
                SidebarPage::Bild => self.render_image_page(ui),
                SidebarPage::Ueber => self.render_about_page(ui),
            });

        self.render_trim_modal(ctx);
    }
}

fn apply_dark_theme(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = BG_WINDOW;
    visuals.window_fill = BG_CARD;
    visuals.extreme_bg_color = Color32::from_rgb(22, 25, 30);
    visuals.widgets.noninteractive.bg_fill = BG_CARD;
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.inactive.bg_fill = Color32::from_rgb(52, 59, 70);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.hovered.bg_fill = BG_HOVER;
    visuals.widgets.active.bg_fill = ACCENT_BLUE;
    visuals.selection.bg_fill = ACCENT_BLUE_DARK;
    ctx.set_visuals(visuals);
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
    let options = eframe::NativeOptions {
        renderer: eframe::Renderer::Wgpu,
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([720.0, 560.0])
            .with_min_inner_size([640.0, 480.0])
            .with_title("Screencraft"),
        ..Default::default()
    };

    eframe::run_native(
        "Screencraft",
        options,
        Box::new(|cc| Ok(Box::new(ScreencraftApp::new(cc)))),
    )
}
