#[cfg(target_os = "windows")]
mod imp {
    use std::ffi::c_void;
    use std::ptr;
    use std::sync::{Arc, Mutex};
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
    const WS_EX_TRANSPARENT: u32 = 0x0000_0020;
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
    const WM_USER_UPDATE: u32 = 0x0401;

    // ColorRef = 0x00BBGGRR
    const TRANSPARENT_KEY: u32 = 0x0001_0101;
    const BANDICAM_RED: u32 = 0x0024_26E4; // RGB(228, 38, 36)
    const BANDICAM_BLUE: u32 = 0x00A6_744C; // RGB(76, 116, 166)
    const HEADER_BG: u32 = 0x002D_2520; // RGB(32, 37, 45)
    const HEADER_H: i32 = 24;

    #[repr(C)]
    struct Rect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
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
        fn BeginPaint(hwnd: Hwnd, lp_paint: *mut PaintStruct) -> Hdc;
        fn EndPaint(hwnd: Hwnd, lp_paint: *const PaintStruct) -> i32;
        fn FillRect(hdc: Hdc, lprc: *const Rect, hbr: Hbrush) -> i32;
        fn DefWindowProcW(hwnd: Hwnd, msg: u32, w_param: Wparam, l_param: Lparam) -> Lresult;
        fn GetMessageW(lp_msg: *mut Msg, hwnd: Hwnd, w_msg_filter_min: u32, w_msg_filter_max: u32) -> i32;
        fn TranslateMessage(lp_msg: *const Msg) -> i32;
        fn DispatchMessageW(lp_msg: *const Msg) -> Lresult;
        fn PostMessageW(hwnd: Hwnd, msg: u32, w_param: Wparam, l_param: Lparam) -> i32;
        fn PostQuitMessage(n_exit_code: i32);
    }

    #[link(name = "gdi32")]
    extern "system" {
        fn CreateSolidBrush(color: u32) -> Hbrush;
        fn DeleteObject(ho: Hgdio) -> i32;
        fn SetBkMode(hdc: Hdc, mode: i32) -> i32;
        fn SetTextColor(hdc: Hdc, color: u32) -> u32;
        fn TextOutW(hdc: Hdc, x: i32, y: i32, lp_string: *const u16, c: i32) -> i32;
    }

    const TRANSPARENT_BK: i32 = 1;
    const WHITE_TEXT: u32 = 0x00FF_FFFF;

    struct SharedState {
        hwnd: usize,
        target: Option<(i32, i32, i32, i32)>,
        recording: bool,
        show_header: bool,
    }

    static OVERLAY_INFO: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    // Packs: bit 63 = recording, bit 62 = show_header, bits 31..16 = width, bits 15..0 = height
    fn pack_info(w: i32, h: i32, recording: bool, show_header: bool) -> u64 {
        let mut v = ((w.clamp(0, 65535) as u64) << 16) | (h.clamp(0, 65535) as u64);
        if recording {
            v |= 1 << 63;
        }
        if show_header {
            v |= 1 << 62;
        }
        v
    }

    unsafe extern "system" fn wnd_proc(
        hwnd: Hwnd,
        msg: u32,
        w_param: Wparam,
        l_param: Lparam,
    ) -> Lresult {
        match msg {
            WM_ERASEBKGND => 1,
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

                let packed = OVERLAY_INFO.load(std::sync::atomic::Ordering::Relaxed);
                let is_rec = (packed & (1 << 63)) != 0;
                let show_header = (packed & (1 << 62)) != 0;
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

                    SetBkMode(hdc, TRANSPARENT_BK);
                    SetTextColor(hdc, WHITE_TEXT);
                    let label = format!("  {cap_w}x{cap_h}");
                    let wide: Vec<u16> = label.encode_utf16().collect();
                    TextOutW(hdc, 8, 4, wide.as_ptr(), wide.len() as i32);

                    let right_txt = if is_rec { "● REC  " } else { "REC  " };
                    let rwide: Vec<u16> = right_txt.encode_utf16().collect();
                    SetTextColor(hdc, if is_rec { BANDICAM_RED } else { WHITE_TEXT });
                    let rx = (rc.right - 68).max(110);
                    TextOutW(hdc, rx, 4, rwide.as_ptr(), rwide.len() as i32);
                }

                let border = 3;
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
        last_key: (Option<(i32, i32, i32, i32)>, bool, bool),
        worker: Option<JoinHandle<()>>,
    }

    impl BorderOverlay {
        pub fn new() -> Self {
            let state = Arc::new(Mutex::new(SharedState {
                hwnd: 0,
                target: None,
                recording: false,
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
                    h_cursor: ptr::null_mut(),
                    hbr_background: ptr::null_mut(),
                    lpsz_menu_name: ptr::null(),
                    lpsz_class_name: class_name.as_ptr(),
                };
                RegisterClassW(&wc);

                let ex_style = WS_EX_TOPMOST
                    | WS_EX_TRANSPARENT
                    | WS_EX_TOOLWINDOW
                    | WS_EX_LAYERED
                    | WS_EX_NOACTIVATE;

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
                // Sorgt dafür, dass der rote Rahmen sichtbar ist, aber nicht mit im Video landet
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
                            .map(|g| (g.target, g.recording, g.show_header));
                        if let Some((Some((x, y, w, h)), rec, hdr)) = snap {
                            OVERLAY_INFO.store(
                                pack_info(w, h, rec, hdr),
                                std::sync::atomic::Ordering::Relaxed,
                            );
                            let wy = if hdr { (y - HEADER_H).max(0) } else { y };
                            let wh = if hdr { h + HEADER_H } else { h };
                            SetWindowPos(hwnd, HWND_TOPMOST, x, wy, w, wh, SWP_NOACTIVATE);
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
                last_key: (None, false, false),
                worker: Some(worker),
            }
        }

        pub fn set_state(
            &mut self,
            rect: Option<(i32, i32, i32, i32)>,
            recording: bool,
            show_header: bool,
        ) {
            let key = (rect, recording, show_header);
            if self.last_key == key {
                return;
            }
            self.last_key = key;
            if let Ok(mut guard) = self.state.lock() {
                guard.target = rect;
                guard.recording = recording;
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
    pub struct BorderOverlay;
    impl BorderOverlay {
        pub fn new() -> Self {
            Self
        }
        pub fn set_state(
            &mut self,
            _rect: Option<(i32, i32, i32, i32)>,
            _recording: bool,
            _show_header: bool,
        ) {
        }
    }
}

pub use imp::BorderOverlay;
