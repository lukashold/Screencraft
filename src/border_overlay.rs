use crate::recorder::{RecordConfig, RecordingSession, ShotFormat};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OverlayEvent {
    StartRecord,
    StopRecord,
    TogglePause,
    Screenshot,
    CloseRegion,
    UpdateRegion { x: i32, y: i32, width: i32, height: i32 },
}

#[derive(Clone)]
pub struct OverlaySnapshot {
    pub record_config: RecordConfig,
    pub shot_format: ShotFormat,
    pub target_bounds: (i32, i32, u32, u32),
}

pub struct OverlayBridge {
    pub session: Mutex<Option<RecordingSession>>,
    pub snapshot: Mutex<Option<OverlaySnapshot>>,
    pub pending_status: Mutex<Option<(String, bool, Option<PathBuf>)>>,
    pub last_ui_tick_ms: AtomicU64,
}

impl OverlayBridge {
    pub fn new() -> Self {
        Self {
            session: Mutex::new(None),
            snapshot: Mutex::new(None),
            pending_status: Mutex::new(None),
            last_ui_tick_ms: AtomicU64::new(now_epoch_ms()),
        }
    }

    pub fn heartbeat(&self) {
        self.last_ui_tick_ms
            .store(now_epoch_ms(), Ordering::Relaxed);
    }

    #[cfg(target_os = "windows")]
    pub fn is_ui_asleep(&self) -> bool {
        now_epoch_ms().saturating_sub(self.last_ui_tick_ms.load(Ordering::Relaxed)) > 350
    }
}

pub fn now_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[cfg(target_os = "windows")]
mod imp {
    use super::{OverlayBridge, OverlayEvent};
    use crate::recorder::{start_recording, take_screenshot_area, CaptureMode, RegionRect};
    use eframe::egui;
    use std::ffi::c_void;
    use std::ptr;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::{Arc, Mutex, OnceLock};
    use std::thread::{self, JoinHandle};

    type Hwnd = *mut c_void;
    type Hinstance = *mut c_void;
    type Hdc = *mut c_void;
    type Hbrush = *mut c_void;
    type Hgdio = *mut c_void;
    type Lresult = isize;
    type Wparam = usize;
    type Lparam = isize;

    const WS_POPUP: u32 = 0x8000_0000;
    const WS_EX_TOPMOST: u32 = 0x0000_0008;
    const WS_EX_TOOLWINDOW: u32 = 0x0000_0080;
    const WS_EX_LAYERED: u32 = 0x0008_0000;
    const WS_EX_NOACTIVATE: u32 = 0x0800_0000;

    const LWA_COLORKEY: u32 = 0x0000_0001;
    const WDA_EXCLUDEFROMCAPTURE: u32 = 0x0000_0011;

    const SW_HIDE: i32 = 0;
    const SW_SHOWNOACTIVATE: i32 = 4;
    const SWP_NOACTIVATE: u32 = 0x0010;
    const HWND_TOPMOST: Hwnd = (-1isize) as Hwnd;

    const WM_DESTROY: u32 = 0x0002;
    const WM_PAINT: u32 = 0x000F;
    const WM_CLOSE: u32 = 0x0010;
    const WM_ERASEBKGND: u32 = 0x0014;
    const WM_MOUSEACTIVATE: u32 = 0x0021;
    const WM_NCHITTEST: u32 = 0x0084;
    const WM_MOUSEMOVE: u32 = 0x0200;
    const WM_LBUTTONDOWN: u32 = 0x0201;
    const WM_LBUTTONUP: u32 = 0x0202;
    const WM_USER_UPDATE: u32 = 0x0401;

    const MA_NOACTIVATE: Lresult = 3;
    const HTTRANSPARENT: Lresult = -1;
    const HTCLIENT: Lresult = 1;

    const DT_CENTER: u32 = 0x0001;
    const DT_VCENTER: u32 = 0x0004;
    const DT_SINGLELINE: u32 = 0x0020;
    const DT_END_ELLIPSIS: u32 = 0x8000;

    const IDC_ARROW: *const u16 = 32512 as *const u16;
    const IDC_SIZENWSE: *const u16 = 32642 as *const u16;
    const IDC_SIZENESW: *const u16 = 32643 as *const u16;
    const IDC_SIZEWE: *const u16 = 32644 as *const u16;
    const IDC_SIZENS: *const u16 = 32645 as *const u16;
    const IDC_SIZEALL: *const u16 = 32646 as *const u16;
    const IDC_HAND: *const u16 = 32649 as *const u16;

    // ColorRef = 0x00BBGGRR (Screencraft Obsidian & Teal Palette)
    const TRANSPARENT_KEY: u32 = 0x0001_0101;
    const BANDICAM_RED: u32 = 0x0044_44EF; // RGB(239, 68, 68)
    const BANDICAM_RED_ACTIVE: u32 = 0x001C_1CB9; // RGB(185, 28, 28)
    const STOP_RED: u32 = 0x003C_3CDC; // RGB(220, 60, 60)
    const BANDICAM_BLUE: u32 = 0x00A6_B814; // Screencraft Teal RGB(20, 184, 166)
    const PAUSE_AMBER: u32 = 0x000B_9EF5; // RGB(245, 158, 11)
    const HEADER_BG: u32 = 0x0024_1C16; // Obsidian RGB(22, 28, 36)
    const HEADER_TOP_LINE: u32 = 0x00A6_B814; // Teal Accent Top Line
    const BTN_BG: u32 = 0x0042_362B; // RGB(43, 54, 66)
    const BTN_DISABLED_BG: u32 = 0x0030_271F; // RGB(31, 39, 48)
    const BTN_CLOSE_BG: u32 = 0x003B_3026; // RGB(38, 48, 59)
    const WHITE_TEXT: u32 = 0x00FF_FFFF;
    const MUTED_TEXT: u32 = 0x00C6_BEB4;
    const DIM_TEXT: u32 = 0x0082_7970;
    const HANDLE_WHITE: u32 = 0x00F2_ECE6;
    const TRANSPARENT_BK: i32 = 1;

    /// Höhere, angenehm bedienbare Kopfleiste oben am Aufnahmebereich
    const HEADER_H: i32 = 40;
    const BORDER_THICK: i32 = 4;
    const RESIZE_GRIP: i32 = 9;
    const CORNER_GRIP: i32 = 14;
    const MIN_REGION_W: i32 = 340;
    const MIN_REGION_H: i32 = 120;

    const BTN_REC_W: i32 = 62;
    const BTN_PAUSE_W: i32 = 52;
    const BTN_STOP_W: i32 = 58;
    const BTN_SHOT_W: i32 = 44;
    const BTN_CLOSE_W: i32 = 28;
    const BTN_GAP: i32 = 5;
    const BTN_PAD_Y: i32 = 6;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Rect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }

    impl Rect {
        fn contains(&self, x: i32, y: i32) -> bool {
            x >= self.left && x < self.right && y >= self.top && y < self.bottom
        }
    }

    #[repr(C)]
    struct PaintStruct {
        hdc: Hdc,
        f_erase: i32,
        rc_paint: Rect,
        f_restore: i32,
        f_inc_update: i32,
        rgb_reserved: [u8; 32],
    }

    #[repr(C)]
    struct Point {
        x: i32,
        y: i32,
    }

    #[repr(C)]
    struct Msg {
        hwnd: Hwnd,
        message: u32,
        w_param: Wparam,
        l_param: Lparam,
        time: u32,
        pt: Point,
        l_private: u32,
    }

    #[repr(C)]
    struct WndClassW {
        style: u32,
        lpfn_wnd_proc: Option<unsafe extern "system" fn(Hwnd, u32, Wparam, Lparam) -> Lresult>,
        cb_cls_extra: i32,
        cb_wnd_extra: i32,
        h_instance: Hinstance,
        h_icon: *mut c_void,
        h_cursor: *mut c_void,
        hbr_background: Hbrush,
        lpsz_menu_name: *const u16,
        lpsz_class_name: *const u16,
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GetModuleHandleW(lp_module_name: *const u16) -> Hinstance;
    }

    #[link(name = "user32")]
    extern "system" {
        fn RegisterClassW(lp_wnd_class: *const WndClassW) -> u16;
        fn CreateWindowExW(
            dw_ex_style: u32,
            lp_class_name: *const u16,
            lp_window_name: *const u16,
            dw_style: u32,
            x: i32,
            y: i32,
            n_width: i32,
            n_height: i32,
            h_wnd_parent: Hwnd,
            h_menu: *mut c_void,
            h_instance: Hinstance,
            lp_param: *mut c_void,
        ) -> Hwnd;
        fn SetLayeredWindowAttributes(hwnd: Hwnd, cr_key: u32, b_alpha: u8, dw_flags: u32) -> i32;
        fn SetWindowDisplayAffinity(hwnd: Hwnd, dw_affinity: u32) -> i32;
        fn SetWindowPos(
            hwnd: Hwnd,
            h_wnd_insert_after: Hwnd,
            x: i32,
            y: i32,
            cx: i32,
            cy: i32,
            u_flags: u32,
        ) -> i32;
        fn ShowWindow(hwnd: Hwnd, n_cmd_show: i32) -> i32;
        fn InvalidateRect(hwnd: Hwnd, lp_rect: *const Rect, b_erase: i32) -> i32;
        fn GetClientRect(hwnd: Hwnd, lp_rect: *mut Rect) -> i32;
        fn GetWindowRect(hwnd: Hwnd, lp_rect: *mut Rect) -> i32;
        fn GetCursorPos(lp_point: *mut Point) -> i32;
        fn ScreenToClient(hwnd: Hwnd, lp_point: *mut Point) -> i32;
        fn SetCapture(hwnd: Hwnd) -> Hwnd;
        fn ReleaseCapture() -> i32;
        fn LoadCursorW(h_instance: Hinstance, lp_cursor_name: *const u16) -> *mut c_void;
        fn SetCursor(h_cursor: *mut c_void) -> *mut c_void;
        fn BeginPaint(hwnd: Hwnd, lp_paint: *mut PaintStruct) -> Hdc;
        fn EndPaint(hwnd: Hwnd, lp_paint: *const PaintStruct) -> i32;
        fn FillRect(hdc: Hdc, lprc: *const Rect, hbr: Hbrush) -> i32;
        fn DrawTextW(
            hdc: Hdc,
            lpch_text: *const u16,
            cch_text: i32,
            lprc: *mut Rect,
            format: u32,
        ) -> i32;
        fn DefWindowProcW(hwnd: Hwnd, msg: u32, w_param: Wparam, l_param: Lparam) -> Lresult;
        fn GetMessageW(
            lp_msg: *mut Msg,
            hwnd: Hwnd,
            w_msg_filter_min: u32,
            w_msg_filter_max: u32,
        ) -> i32;
        fn TranslateMessage(lp_msg: *const Msg) -> i32;
        fn DispatchMessageW(lp_msg: *const Msg) -> Lresult;
        fn PostMessageW(hwnd: Hwnd, msg: u32, w_param: Wparam, l_param: Lparam) -> i32;
        fn PostQuitMessage(n_exit_code: i32);
    }

    #[link(name = "gdi32")]
    extern "system" {
        fn CreateSolidBrush(color: u32) -> Hbrush;
        fn CreateFontW(
            c_height: i32,
            c_width: i32,
            c_escapement: i32,
            c_orientation: i32,
            c_weight: i32,
            b_italic: u32,
            b_underline: u32,
            b_strike_out: u32,
            i_char_set: u32,
            i_out_precision: u32,
            i_clip_precision: u32,
            i_quality: u32,
            i_pitch_and_family: u32,
            psz_face_name: *const u16,
        ) -> Hgdio;
        fn SelectObject(hdc: Hdc, h: Hgdio) -> Hgdio;
        fn DeleteObject(ho: Hgdio) -> i32;
        fn SetBkMode(hdc: Hdc, mode: i32) -> i32;
        fn SetTextColor(hdc: Hdc, color: u32) -> u32;
    }

    struct SharedState {
        hwnd: usize,
        target: Option<(i32, i32, i32, i32)>,
        recording: bool,
        paused: bool,
        show_header: bool,
    }

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum DragMode {
        None,
        Move,
        ResizeLeft,
        ResizeRight,
        ResizeTop,
        ResizeBottom,
        ResizeTopLeft,
        ResizeTopRight,
        ResizeBottomLeft,
        ResizeBottomRight,
    }

    struct DragState {
        mode: DragMode,
        start_cursor_x: i32,
        start_cursor_y: i32,
        start_win_x: i32,
        start_win_y: i32,
        start_win_w: i32,
        start_win_h: i32,
    }

    static OVERLAY_INFO: AtomicU64 = AtomicU64::new(0);
    static EVENTS: OnceLock<Mutex<Vec<OverlayEvent>>> = OnceLock::new();
    static EGUI_CTX: OnceLock<Mutex<Option<egui::Context>>> = OnceLock::new();
    static BRIDGE_SLOT: OnceLock<Mutex<Option<Arc<OverlayBridge>>>> = OnceLock::new();
    static DRAG: OnceLock<Mutex<DragState>> = OnceLock::new();

    fn events_queue() -> &'static Mutex<Vec<OverlayEvent>> {
        EVENTS.get_or_init(|| Mutex::new(Vec::new()))
    }

    fn egui_ctx_slot() -> &'static Mutex<Option<egui::Context>> {
        EGUI_CTX.get_or_init(|| Mutex::new(None))
    }

    fn bridge_slot() -> &'static Mutex<Option<Arc<OverlayBridge>>> {
        BRIDGE_SLOT.get_or_init(|| Mutex::new(None))
    }

    fn drag_slot() -> &'static Mutex<DragState> {
        DRAG.get_or_init(|| {
            Mutex::new(DragState {
                mode: DragMode::None,
                start_cursor_x: 0,
                start_cursor_y: 0,
                start_win_x: 0,
                start_win_y: 0,
                start_win_w: 0,
                start_win_h: 0,
            })
        })
    }

    fn push_event(ev: OverlayEvent) {
        if let Ok(mut q) = events_queue().lock() {
            q.push(ev);
        }
        if let Ok(guard) = egui_ctx_slot().lock() {
            if let Some(ref ctx) = *guard {
                ctx.request_repaint();
            }
        }
    }

    fn update_snapshot_region(x: i32, y: i32, width: i32, height: i32) {
        let Some(bridge) = bridge_slot().lock().ok().and_then(|g| g.clone()) else {
            return;
        };
        if let Ok(mut snap_guard) = bridge.snapshot.lock() {
            if let Some(ref mut snap) = *snap_guard {
                let (bx, by, bw, bh) = snap.target_bounds;
                if let CaptureMode::ScreenRegion(ref mut reg) = snap.record_config.capture_mode {
                    let clamped_w = (width.max(64) as u32).min(bw);
                    let clamped_h = (height.max(64) as u32).min(bh);
                    let max_x = bw.saturating_sub(clamped_w);
                    let max_y = bh.saturating_sub(clamped_h);
                    reg.width = clamped_w;
                    reg.height = clamped_h;
                    reg.x = (x - bx).max(0).min(max_x as i32) as u32;
                    reg.y = (y - by).max(0).min(max_y as i32) as u32;
                }
            }
        };
    }

    /// Führt REC / STOP / Pause / Foto direkt aus, wenn das Hauptfenster minimiert ist.
    fn handle_button_click(hwnd: Hwnd, ev: OverlayEvent) {
        let bridge_opt = bridge_slot().lock().ok().and_then(|g| g.clone());
        let ui_asleep = bridge_opt
            .as_ref()
            .map(|b| b.is_ui_asleep())
            .unwrap_or(false);

        if !ui_asleep {
            push_event(ev);
            return;
        }

        let Some(bridge) = bridge_opt else {
            push_event(ev);
            return;
        };

        let hwnd_addr = hwnd as usize;
        match ev {
            OverlayEvent::StartRecord => {
                thread::spawn(move || {
                    let already_rec = bridge
                        .session
                        .lock()
                        .map(|g| g.is_some())
                        .unwrap_or(false);
                    if already_rec {
                        return;
                    }
                    if let Some(snap) = bridge.snapshot.lock().ok().and_then(|g| g.clone()) {
                        match start_recording(snap.record_config) {
                            Ok(session) => {
                                if let Ok(mut g) = bridge.session.lock() {
                                    *g = Some(session);
                                }
                                let packed = OVERLAY_INFO.load(Ordering::Relaxed);
                                let cap_w = ((packed >> 16) & 0xFFFF) as i32;
                                let cap_h = (packed & 0xFFFF) as i32;
                                OVERLAY_INFO.store(
                                    pack_info(cap_w, cap_h, true, false, true),
                                    Ordering::Relaxed,
                                );
                                unsafe {
                                    InvalidateRect(hwnd_addr as Hwnd, ptr::null(), 1);
                                }
                            }
                            Err(err) => {
                                if let Ok(mut st) = bridge.pending_status.lock() {
                                    *st = Some((err, true, None));
                                }
                            }
                        }
                    }
                    if let Ok(guard) = egui_ctx_slot().lock() {
                        if let Some(ref ctx) = *guard {
                            ctx.request_repaint();
                        }
                    }
                });
            }
            OverlayEvent::StopRecord => {
                thread::spawn(move || {
                    let existing = bridge.session.lock().ok().and_then(|mut g| g.take());
                    if let Some(session) = existing {
                        let res = session.stop();
                        let packed = OVERLAY_INFO.load(Ordering::Relaxed);
                        let cap_w = ((packed >> 16) & 0xFFFF) as i32;
                        let cap_h = (packed & 0xFFFF) as i32;
                        OVERLAY_INFO.store(
                            pack_info(cap_w, cap_h, false, false, true),
                            Ordering::Relaxed,
                        );
                        unsafe {
                            InvalidateRect(hwnd_addr as Hwnd, ptr::null(), 1);
                        }
                        if let Ok(mut st) = bridge.pending_status.lock() {
                            match res {
                                Ok(path) => {
                                    let name = path
                                        .file_name()
                                        .and_then(|n| n.to_str())
                                        .unwrap_or("Aufnahme");
                                    *st = Some((
                                        format!("Aufnahme gespeichert: {name}"),
                                        false,
                                        Some(path),
                                    ));
                                }
                                Err(err) => {
                                    *st = Some((err, true, None));
                                }
                            }
                        }
                    }
                    if let Ok(guard) = egui_ctx_slot().lock() {
                        if let Some(ref ctx) = *guard {
                            ctx.request_repaint();
                        }
                    }
                });
            }
            OverlayEvent::TogglePause => {
                if let Ok(mut g) = bridge.session.lock() {
                    if let Some(ref mut s) = *g {
                        s.toggle_pause();
                        let paused = s.is_paused();
                        let packed = OVERLAY_INFO.load(Ordering::Relaxed);
                        let cap_w = ((packed >> 16) & 0xFFFF) as i32;
                        let cap_h = (packed & 0xFFFF) as i32;
                        OVERLAY_INFO.store(
                            pack_info(cap_w, cap_h, true, paused, true),
                            Ordering::Relaxed,
                        );
                        unsafe {
                            InvalidateRect(hwnd, ptr::null(), 1);
                        }
                    }
                }
            }
            OverlayEvent::Screenshot => {
                thread::spawn(move || {
                    if let Some(snap) = bridge.snapshot.lock().ok().and_then(|g| g.clone()) {
                        let reg: Option<RegionRect> = match snap.record_config.capture_mode {
                            CaptureMode::ScreenRegion(r) => Some(r),
                            _ => None,
                        };
                        let res = take_screenshot_area(
                            snap.record_config.monitor_target,
                            &snap.record_config.output_dir,
                            snap.shot_format,
                            reg,
                        );
                        if let Ok(mut st) = bridge.pending_status.lock() {
                            match res {
                                Ok(path) => {
                                    let name = path
                                        .file_name()
                                        .and_then(|n| n.to_str())
                                        .unwrap_or("Screenshot");
                                    *st = Some((
                                        format!("Screenshot gespeichert: {name}"),
                                        false,
                                        Some(path),
                                    ));
                                }
                                Err(err) => {
                                    *st = Some((err, true, None));
                                }
                            }
                        }
                    }
                });
            }
            OverlayEvent::CloseRegion => {
                let is_rec = bridge
                    .session
                    .lock()
                    .map(|g| g.is_some())
                    .unwrap_or(false);
                if !is_rec {
                    unsafe {
                        ShowWindow(hwnd, SW_HIDE);
                    }
                    push_event(OverlayEvent::CloseRegion);
                }
            }
            OverlayEvent::UpdateRegion { .. } => {}
        }
    }

    // Packs: bit 63 = recording, bit 62 = show_header, bit 61 = paused, bits 31..16 = width, bits 15..0 = height
    fn pack_info(w: i32, h: i32, recording: bool, paused: bool, show_header: bool) -> u64 {
        let mut v = ((w.clamp(0, 65535) as u64) << 16) | (h.clamp(0, 65535) as u64);
        if recording {
            v |= 1 << 63;
        }
        if show_header {
            v |= 1 << 62;
        }
        if paused {
            v |= 1 << 61;
        }
        v
    }

    struct HeaderButtons {
        rec: Rect,
        pause: Rect,
        stop: Rect,
        shot: Rect,
        close: Rect,
    }

    fn compute_header_buttons(win_w: i32) -> HeaderButtons {
        let top = BTN_PAD_Y + 2;
        let bottom = HEADER_H - BTN_PAD_Y;

        let close_r = win_w - 8;
        let close = Rect {
            left: close_r - BTN_CLOSE_W,
            top,
            right: close_r,
            bottom,
        };

        let shot_r = close.left - BTN_GAP;
        let shot = Rect {
            left: shot_r - BTN_SHOT_W,
            top,
            right: shot_r,
            bottom,
        };

        let stop_r = shot.left - BTN_GAP;
        let stop = Rect {
            left: stop_r - BTN_STOP_W,
            top,
            right: stop_r,
            bottom,
        };

        let pause_r = stop.left - BTN_GAP;
        let pause = Rect {
            left: pause_r - BTN_PAUSE_W,
            top,
            right: pause_r,
            bottom,
        };

        let rec_r = pause.left - BTN_GAP;
        let rec = Rect {
            left: rec_r - BTN_REC_W,
            top,
            right: rec_r,
            bottom,
        };

        HeaderButtons {
            rec,
            pause,
            stop,
            shot,
            close,
        }
    }

    /// Bestimmt für einen Client-Punkt `(x, y)`, ob ein Rand/Eck-Resize-Griff getroffen wurde.
    fn hit_resize_mode(x: i32, y: i32, w: i32, h: i32) -> DragMode {
        let on_left = x >= 0 && x < RESIZE_GRIP;
        let on_right = x >= w - RESIZE_GRIP && x <= w;
        let on_top = y >= 0 && y < 6;
        let on_bottom = y >= h - RESIZE_GRIP && y <= h;

        let near_left = x >= 0 && x < CORNER_GRIP;
        let near_right = x >= w - CORNER_GRIP && x <= w;
        let near_top = y >= 0 && y < CORNER_GRIP;
        let near_bottom = y >= h - CORNER_GRIP && y <= h;

        // Ecken zuerst (Diagonal-Pfeile ⤡ / ⤢)
        if near_bottom && near_right {
            return DragMode::ResizeBottomRight;
        }
        if near_bottom && near_left {
            return DragMode::ResizeBottomLeft;
        }
        if near_top && near_left && (on_top || on_left) {
            return DragMode::ResizeTopLeft;
        }
        if near_top && near_right && (on_top || on_right) {
            return DragMode::ResizeTopRight;
        }

        // Kanten (↔ / ↕)
        if on_bottom {
            return DragMode::ResizeBottom;
        }
        if on_left && y >= HEADER_H - 4 {
            return DragMode::ResizeLeft;
        }
        if on_right && y >= HEADER_H - 4 {
            return DragMode::ResizeRight;
        }
        if on_top {
            return DragMode::ResizeTop;
        }
        DragMode::None
    }

    fn cursor_for_mode(mode: DragMode) -> *const u16 {
        match mode {
            DragMode::ResizeLeft | DragMode::ResizeRight => IDC_SIZEWE,
            DragMode::ResizeTop | DragMode::ResizeBottom => IDC_SIZENS,
            DragMode::ResizeTopLeft | DragMode::ResizeBottomRight => IDC_SIZENWSE,
            DragMode::ResizeTopRight | DragMode::ResizeBottomLeft => IDC_SIZENESW,
            DragMode::Move => IDC_SIZEALL,
            DragMode::None => IDC_ARROW,
        }
    }

    unsafe fn draw_button(hdc: Hdc, mut r: Rect, bg: u32, fg: u32, text: &str) {
        let br = CreateSolidBrush(bg);
        FillRect(hdc, &r, br);
        DeleteObject(br);

        SetBkMode(hdc, TRANSPARENT_BK);
        SetTextColor(hdc, fg);
        let wide: Vec<u16> = text.encode_utf16().collect();
        DrawTextW(
            hdc,
            wide.as_ptr(),
            wide.len() as i32,
            &mut r,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );
    }

    unsafe extern "system" fn wnd_proc(
        hwnd: Hwnd,
        msg: u32,
        w_param: Wparam,
        l_param: Lparam,
    ) -> Lresult {
        match msg {
            WM_ERASEBKGND => 1,
            WM_MOUSEACTIVATE => MA_NOACTIVATE,
            WM_NCHITTEST => {
                let packed = OVERLAY_INFO.load(Ordering::Relaxed);
                let is_rec = (packed & (1 << 63)) != 0;
                let show_header = (packed & (1 << 62)) != 0;
                if !show_header {
                    return HTTRANSPARENT;
                }
                let mut pt = Point {
                    x: (l_param & 0xFFFF) as i16 as i32,
                    y: ((l_param >> 16) & 0xFFFF) as i16 as i32,
                };
                ScreenToClient(hwnd, &mut pt);
                let mut rc = Rect {
                    left: 0,
                    top: 0,
                    right: 0,
                    bottom: 0,
                };
                GetClientRect(hwnd, &mut rc);

                if pt.y >= 0 && pt.y < HEADER_H {
                    return HTCLIENT;
                }
                if !is_rec && hit_resize_mode(pt.x, pt.y, rc.right, rc.bottom) != DragMode::None {
                    return HTCLIENT;
                }
                HTTRANSPARENT
            }
            WM_MOUSEMOVE => {
                let packed = OVERLAY_INFO.load(Ordering::Relaxed);
                let is_rec = (packed & (1 << 63)) != 0;
                let show_header = (packed & (1 << 62)) != 0;
                let is_paused = (packed & (1 << 61)) != 0;

                let active_drag = drag_slot().lock().ok().and_then(|d| {
                    if d.mode != DragMode::None {
                        Some((
                            d.mode,
                            d.start_cursor_x,
                            d.start_cursor_y,
                            d.start_win_x,
                            d.start_win_y,
                            d.start_win_w,
                            d.start_win_h,
                        ))
                    } else {
                        None
                    }
                });

                if let Some((mode, scx, scy, swx, swy, sww, swh)) = active_drag {
                    let mut cur = Point { x: 0, y: 0 };
                    GetCursorPos(&mut cur);
                    let dx = cur.x - scx;
                    let dy = cur.y - scy;

                    let mut nx = swx;
                    let mut ny = swy;
                    let mut nw = sww;
                    let mut nh = swh; // Gesamthöhe inkl. HEADER_H
                    let min_wh = MIN_REGION_H + HEADER_H;

                    match mode {
                        DragMode::Move => {
                            nx = swx + dx;
                            ny = (swy + dy).max(0);
                        }
                        DragMode::ResizeRight => {
                            nw = (sww + dx).max(MIN_REGION_W);
                        }
                        DragMode::ResizeBottom => {
                            nh = (swh + dy).max(min_wh);
                        }
                        DragMode::ResizeLeft => {
                            let max_dx = sww - MIN_REGION_W;
                            let clamped_dx = dx.min(max_dx);
                            nx = swx + clamped_dx;
                            nw = sww - clamped_dx;
                        }
                        DragMode::ResizeTop => {
                            let max_dy = swh - min_wh;
                            let clamped_dy = dy.min(max_dy).max(-swy);
                            ny = swy + clamped_dy;
                            nh = swh - clamped_dy;
                        }
                        DragMode::ResizeBottomRight => {
                            nw = (sww + dx).max(MIN_REGION_W);
                            nh = (swh + dy).max(min_wh);
                        }
                        DragMode::ResizeBottomLeft => {
                            let clamped_dx = dx.min(sww - MIN_REGION_W);
                            nx = swx + clamped_dx;
                            nw = sww - clamped_dx;
                            nh = (swh + dy).max(min_wh);
                        }
                        DragMode::ResizeTopRight => {
                            nw = (sww + dx).max(MIN_REGION_W);
                            let clamped_dy = dy.min(swh - min_wh).max(-swy);
                            ny = swy + clamped_dy;
                            nh = swh - clamped_dy;
                        }
                        DragMode::ResizeTopLeft => {
                            let clamped_dx = dx.min(sww - MIN_REGION_W);
                            nx = swx + clamped_dx;
                            nw = sww - clamped_dx;
                            let clamped_dy = dy.min(swh - min_wh).max(-swy);
                            ny = swy + clamped_dy;
                            nh = swh - clamped_dy;
                        }
                        DragMode::None => {}
                    }

                    let cap_w = nw.max(MIN_REGION_W);
                    let cap_h = (nh - HEADER_H).max(MIN_REGION_H);
                    OVERLAY_INFO.store(
                        pack_info(cap_w, cap_h, is_rec, is_paused, show_header),
                        Ordering::Relaxed,
                    );
                    SetWindowPos(hwnd, HWND_TOPMOST, nx, ny, nw, nh, SWP_NOACTIVATE);
                    InvalidateRect(hwnd, ptr::null(), 1);
                    update_snapshot_region(nx, ny + HEADER_H, cap_w, cap_h);
                    push_event(OverlayEvent::UpdateRegion {
                        x: nx,
                        y: ny + HEADER_H,
                        width: cap_w,
                        height: cap_h,
                    });
                    SetCursor(LoadCursorW(ptr::null_mut(), cursor_for_mode(mode)));
                    return 0;
                }

                if show_header {
                    let cx = (l_param & 0xFFFF) as i16 as i32;
                    let cy = ((l_param >> 16) & 0xFFFF) as i16 as i32;
                    let mut rc = Rect {
                        left: 0,
                        top: 0,
                        right: 0,
                        bottom: 0,
                    };
                    GetClientRect(hwnd, &mut rc);
                    let btns = compute_header_buttons(rc.right);
                    let on_btn = btns.rec.contains(cx, cy)
                        || btns.pause.contains(cx, cy)
                        || btns.stop.contains(cx, cy)
                        || btns.shot.contains(cx, cy)
                        || btns.close.contains(cx, cy);

                    let cursor = if on_btn {
                        IDC_HAND
                    } else if !is_rec {
                        let rmode = hit_resize_mode(cx, cy, rc.right, rc.bottom);
                        if rmode != DragMode::None {
                            cursor_for_mode(rmode)
                        } else if cy >= 0 && cy < HEADER_H {
                            IDC_SIZEALL
                        } else {
                            IDC_ARROW
                        }
                    } else {
                        IDC_ARROW
                    };
                    SetCursor(LoadCursorW(ptr::null_mut(), cursor));
                }
                0
            }
            WM_LBUTTONDOWN => {
                let packed = OVERLAY_INFO.load(Ordering::Relaxed);
                let is_rec = (packed & (1 << 63)) != 0;
                let show_header = (packed & (1 << 62)) != 0;
                if !show_header {
                    return 0;
                }
                let cx = (l_param & 0xFFFF) as i16 as i32;
                let cy = ((l_param >> 16) & 0xFFFF) as i16 as i32;
                let mut rc = Rect {
                    left: 0,
                    top: 0,
                    right: 0,
                    bottom: 0,
                };
                GetClientRect(hwnd, &mut rc);
                let btns = compute_header_buttons(rc.right);

                if btns.rec.contains(cx, cy) {
                    if !is_rec {
                        handle_button_click(hwnd, OverlayEvent::StartRecord);
                    }
                    return 0;
                }
                if btns.pause.contains(cx, cy) {
                    if is_rec {
                        handle_button_click(hwnd, OverlayEvent::TogglePause);
                    }
                    return 0;
                }
                if btns.stop.contains(cx, cy) {
                    if is_rec {
                        handle_button_click(hwnd, OverlayEvent::StopRecord);
                    }
                    return 0;
                }
                if btns.shot.contains(cx, cy) {
                    handle_button_click(hwnd, OverlayEvent::Screenshot);
                    return 0;
                }
                if btns.close.contains(cx, cy) {
                    if !is_rec {
                        handle_button_click(hwnd, OverlayEvent::CloseRegion);
                    }
                    return 0;
                }

                if !is_rec {
                    let rmode = hit_resize_mode(cx, cy, rc.right, rc.bottom);
                    let mode = if rmode != DragMode::None {
                        rmode
                    } else if cy >= 0 && cy < HEADER_H {
                        DragMode::Move
                    } else {
                        DragMode::None
                    };
                    if mode != DragMode::None {
                        let mut cur = Point { x: 0, y: 0 };
                        let mut wr = Rect {
                            left: 0,
                            top: 0,
                            right: 0,
                            bottom: 0,
                        };
                        GetCursorPos(&mut cur);
                        GetWindowRect(hwnd, &mut wr);
                        if let Ok(mut d) = drag_slot().lock() {
                            d.mode = mode;
                            d.start_cursor_x = cur.x;
                            d.start_cursor_y = cur.y;
                            d.start_win_x = wr.left;
                            d.start_win_y = wr.top;
                            d.start_win_w = wr.right - wr.left;
                            d.start_win_h = wr.bottom - wr.top;
                        }
                        SetCursor(LoadCursorW(ptr::null_mut(), cursor_for_mode(mode)));
                        SetCapture(hwnd);
                    }
                }
                0
            }
            WM_LBUTTONUP => {
                let was_dragging = if let Ok(mut d) = drag_slot().lock() {
                    let prev = d.mode != DragMode::None;
                    d.mode = DragMode::None;
                    prev
                } else {
                    false
                };
                if was_dragging {
                    ReleaseCapture();
                }
                0
            }
            WM_PAINT => {
                let mut ps: PaintStruct = std::mem::zeroed();
                let hdc = BeginPaint(hwnd, &mut ps);
                let mut rc = Rect {
                    left: 0,
                    top: 0,
                    right: 0,
                    bottom: 0,
                };
                GetClientRect(hwnd, &mut rc);

                let bg_brush = CreateSolidBrush(TRANSPARENT_KEY);
                FillRect(hdc, &rc, bg_brush);
                DeleteObject(bg_brush);

                let packed = OVERLAY_INFO.load(Ordering::Relaxed);
                let is_rec = (packed & (1 << 63)) != 0;
                let show_header = (packed & (1 << 62)) != 0;
                let is_paused = (packed & (1 << 61)) != 0;
                let cap_w = ((packed >> 16) & 0xFFFF) as i32;
                let cap_h = (packed & 0xFFFF) as i32;

                let border_top = if show_header { HEADER_H } else { 0 };
                if show_header && rc.bottom > HEADER_H {
                    let hdr = Rect {
                        left: rc.left,
                        top: rc.top,
                        right: rc.right,
                        bottom: HEADER_H,
                    };
                    let hdr_brush = CreateSolidBrush(HEADER_BG);
                    FillRect(hdc, &hdr, hdr_brush);
                    DeleteObject(hdr_brush);

                    // Dezente obere Akzentlinie
                    let top_line = Rect {
                        left: rc.left,
                        top: rc.top,
                        right: rc.right,
                        bottom: rc.top + 2,
                    };
                    let tl_brush = CreateSolidBrush(if is_rec { BANDICAM_RED } else { HEADER_TOP_LINE });
                    FillRect(hdc, &top_line, tl_brush);
                    DeleteObject(tl_brush);

                    let face: Vec<u16> = "Segoe UI\0".encode_utf16().collect();
                    let font = CreateFontW(
                        -14,
                        0,
                        0,
                        0,
                        600,
                        0,
                        0,
                        0,
                        1,
                        0,
                        0,
                        5,
                        0,
                        face.as_ptr(),
                    );
                    let old_font = if !font.is_null() {
                        SelectObject(hdc, font)
                    } else {
                        ptr::null_mut()
                    };

                    let btns = compute_header_buttons(rc.right);

                    SetBkMode(hdc, TRANSPARENT_BK);
                    SetTextColor(hdc, if is_rec { WHITE_TEXT } else { MUTED_TEXT });
                    let label = if is_rec && is_paused {
                        format!("{cap_w} × {cap_h}  •  PAUSIERT")
                    } else if is_rec {
                        format!("{cap_w} × {cap_h}  •  AUFNAHME")
                    } else {
                        format!("{cap_w} × {cap_h}  •  Ziehen")
                    };
                    let wide: Vec<u16> = label.encode_utf16().collect();
                    let mut label_rc = Rect {
                        left: 12,
                        top: 2,
                        right: (btns.rec.left - 8).max(14),
                        bottom: HEADER_H,
                    };
                    if label_rc.right > label_rc.left + 16 {
                        DrawTextW(
                            hdc,
                            wide.as_ptr(),
                            wide.len() as i32,
                            &mut label_rc,
                            DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
                        );
                    }

                    // 1) REC Button (immer sichtbar)
                    let (rec_bg, rec_fg) = if is_rec {
                        (BANDICAM_RED_ACTIVE, MUTED_TEXT)
                    } else {
                        (BANDICAM_RED, WHITE_TEXT)
                    };
                    draw_button(hdc, btns.rec, rec_bg, rec_fg, "REC");

                    // 2) PAUSE Button (immer sichtbar)
                    let (p_bg, p_fg, p_txt) = if is_rec && is_paused {
                        (PAUSE_AMBER, WHITE_TEXT, "Weiter")
                    } else if is_rec {
                        (BTN_BG, WHITE_TEXT, "Pause")
                    } else {
                        (BTN_DISABLED_BG, DIM_TEXT, "Pause")
                    };
                    draw_button(hdc, btns.pause, p_bg, p_fg, p_txt);

                    // 3) STOP Button (immer sichtbar)
                    let (st_bg, st_fg) = if is_rec {
                        (STOP_RED, WHITE_TEXT)
                    } else {
                        (BTN_DISABLED_BG, DIM_TEXT)
                    };
                    draw_button(hdc, btns.stop, st_bg, st_fg, "STOP");

                    // 4) Foto & X
                    draw_button(hdc, btns.shot, BTN_BG, WHITE_TEXT, "Foto");
                    let (cl_bg, cl_fg) = if is_rec {
                        (BTN_DISABLED_BG, DIM_TEXT)
                    } else {
                        (BTN_CLOSE_BG, WHITE_TEXT)
                    };
                    draw_button(hdc, btns.close, cl_bg, cl_fg, "X");

                    if !font.is_null() {
                        SelectObject(hdc, old_font);
                        DeleteObject(font);
                    }
                }

                let border = if show_header { BORDER_THICK } else { 3 };
                let frame_col = if is_rec || !show_header {
                    BANDICAM_RED
                } else {
                    BANDICAM_BLUE
                };
                let frame_brush = CreateSolidBrush(frame_col);
                let top = Rect {
                    left: rc.left,
                    top: border_top,
                    right: rc.right,
                    bottom: (border_top + border).min(rc.bottom),
                };
                let bottom = Rect {
                    left: rc.left,
                    top: (rc.bottom - border).max(border_top),
                    right: rc.right,
                    bottom: rc.bottom,
                };
                let left = Rect {
                    left: rc.left,
                    top: border_top,
                    right: (rc.left + border).min(rc.right),
                    bottom: rc.bottom,
                };
                let right = Rect {
                    left: (rc.right - border).max(rc.left),
                    top: border_top,
                    right: rc.right,
                    bottom: rc.bottom,
                };
                FillRect(hdc, &top, frame_brush);
                FillRect(hdc, &bottom, frame_brush);
                FillRect(hdc, &left, frame_brush);
                FillRect(hdc, &right, frame_brush);
                DeleteObject(frame_brush);

                // Sichtbare Eck- & Kanten-Griffe (zum Kleiner-/Größerziehen im Leerlauf)
                if show_header && !is_rec {
                    let grip_brush = CreateSolidBrush(HANDLE_WHITE);
                    let g = 8;
                    let mid_x = (rc.left + rc.right) / 2;
                    let mid_y = (border_top + rc.bottom) / 2;
                    let handles = [
                        // Unten-Links & Unten-Rechts
                        Rect { left: rc.left, top: rc.bottom - g, right: rc.left + g, bottom: rc.bottom },
                        Rect { left: rc.right - g, top: rc.bottom - g, right: rc.right, bottom: rc.bottom },
                        // Kanten-Mitte (Links, Rechts, Unten)
                        Rect { left: rc.left, top: mid_y - 12, right: rc.left + 6, bottom: mid_y + 12 },
                        Rect { left: rc.right - 6, top: mid_y - 12, right: rc.right, bottom: mid_y + 12 },
                        Rect { left: mid_x - 14, top: rc.bottom - 6, right: mid_x + 14, bottom: rc.bottom },
                    ];
                    for h in handles {
                        FillRect(hdc, &h, grip_brush);
                    }
                    DeleteObject(grip_brush);
                }

                EndPaint(hwnd, &ps);
                0
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                0
            }
            _ => DefWindowProcW(hwnd, msg, w_param, l_param),
        }
    }

    pub struct BorderOverlay {
        state: Arc<Mutex<SharedState>>,
        last_key: (Option<(i32, i32, i32, i32)>, bool, bool, bool),
        worker: Option<JoinHandle<()>>,
    }

    impl BorderOverlay {
        pub fn new(bridge: Arc<OverlayBridge>) -> Self {
            if let Ok(mut slot) = bridge_slot().lock() {
                *slot = Some(bridge);
            }
            let state = Arc::new(Mutex::new(SharedState {
                hwnd: 0,
                target: None,
                recording: false,
                paused: false,
                show_header: false,
            }));
            let state_clone = Arc::clone(&state);

            let worker = thread::spawn(move || unsafe {
                let h_instance = GetModuleHandleW(ptr::null());
                let class_name: Vec<u16> = "ScreencraftRedBorderOverlay\0".encode_utf16().collect();
                let wc = WndClassW {
                    style: 0,
                    lpfn_wnd_proc: Some(wnd_proc),
                    cb_cls_extra: 0,
                    cb_wnd_extra: 0,
                    h_instance,
                    h_icon: ptr::null_mut(),
                    h_cursor: LoadCursorW(ptr::null_mut(), IDC_ARROW),
                    hbr_background: ptr::null_mut(),
                    lpsz_menu_name: ptr::null(),
                    lpsz_class_name: class_name.as_ptr(),
                };
                RegisterClassW(&wc);

                let ex_style =
                    WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_NOACTIVATE;

                let hwnd = CreateWindowExW(
                    ex_style,
                    class_name.as_ptr(),
                    class_name.as_ptr(),
                    WS_POPUP,
                    0,
                    0,
                    100,
                    100,
                    ptr::null_mut(),
                    ptr::null_mut(),
                    h_instance,
                    ptr::null_mut(),
                );
                if hwnd.is_null() {
                    return;
                }

                SetLayeredWindowAttributes(hwnd, TRANSPARENT_KEY, 0, LWA_COLORKEY);
                let _ = SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE);

                {
                    if let Ok(mut guard) = state_clone.lock() {
                        guard.hwnd = hwnd as usize;
                        if let Some((x, y, w, h)) = guard.target {
                            SetWindowPos(hwnd, HWND_TOPMOST, x, y, w, h, SWP_NOACTIVATE);
                            ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                            InvalidateRect(hwnd, ptr::null(), 1);
                        }
                    }
                }

                let mut msg: Msg = std::mem::zeroed();
                while GetMessageW(&mut msg, ptr::null_mut(), 0, 0) > 0 {
                    if msg.message == WM_USER_UPDATE {
                        let snap = state_clone
                            .lock()
                            .ok()
                            .map(|g| (g.target, g.recording, g.paused, g.show_header));
                        if let Some((Some((x, y, w, h)), rec, paused, hdr)) = snap {
                            let eff_w = if hdr { w.max(MIN_REGION_W) } else { w };
                            let eff_h = if hdr { h.max(MIN_REGION_H) } else { h };
                            OVERLAY_INFO.store(
                                pack_info(eff_w, eff_h, rec, paused, hdr),
                                Ordering::Relaxed,
                            );
                            let wy = if hdr { (y - HEADER_H).max(0) } else { y };
                            let wh = if hdr { eff_h + HEADER_H } else { eff_h };
                            let dragging = drag_slot()
                                .lock()
                                .map(|d| d.mode != DragMode::None)
                                .unwrap_or(false);
                            if !dragging {
                                SetWindowPos(hwnd, HWND_TOPMOST, x, wy, eff_w, wh, SWP_NOACTIVATE);
                            }
                            ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                            InvalidateRect(hwnd, ptr::null(), 1);
                        } else {
                            ShowWindow(hwnd, SW_HIDE);
                        }
                        continue;
                    }
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            });

            Self {
                state,
                last_key: (None, false, false, false),
                worker: Some(worker),
            }
        }

        pub fn set_egui_ctx(&self, ctx: egui::Context) {
            if let Ok(mut slot) = egui_ctx_slot().lock() {
                if slot.is_none() {
                    *slot = Some(ctx);
                }
            }
        }

        pub fn drain_events(&self) -> Vec<OverlayEvent> {
            if let Ok(mut q) = events_queue().lock() {
                std::mem::take(&mut *q)
            } else {
                Vec::new()
            }
        }

        pub fn set_state(
            &mut self,
            rect: Option<(i32, i32, i32, i32)>,
            recording: bool,
            paused: bool,
            show_header: bool,
        ) {
            let key = (rect, recording, paused, show_header);
            if self.last_key == key {
                return;
            }
            self.last_key = key;
            if let Ok(mut guard) = self.state.lock() {
                guard.target = rect;
                guard.recording = recording;
                guard.paused = paused;
                guard.show_header = show_header;
                if guard.hwnd != 0 {
                    unsafe {
                        PostMessageW(guard.hwnd as Hwnd, WM_USER_UPDATE, 0, 0);
                    }
                }
            }
        }
    }

    impl Drop for BorderOverlay {
        fn drop(&mut self) {
            if let Ok(guard) = self.state.lock() {
                if guard.hwnd != 0 {
                    unsafe {
                        PostMessageW(guard.hwnd as Hwnd, WM_CLOSE, 0, 0);
                    }
                }
            }
            if let Some(handle) = self.worker.take() {
                let _ = handle.join();
            }
        }
    }
}

#[cfg(not(target_os = "windows"))]
mod imp {
    use super::{OverlayBridge, OverlayEvent};
    use eframe::egui;
    use std::sync::Arc;

    pub struct BorderOverlay;
    impl BorderOverlay {
        pub fn new(_bridge: Arc<OverlayBridge>) -> Self {
            Self
        }
        pub fn set_egui_ctx(&self, _ctx: egui::Context) {}
        pub fn drain_events(&self) -> Vec<OverlayEvent> {
            Vec::new()
        }
        pub fn set_state(
            &mut self,
            _rect: Option<(i32, i32, i32, i32)>,
            _recording: bool,
            _paused: bool,
            _show_header: bool,
        ) {
        }
    }
}

pub use imp::BorderOverlay;
