use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::Duration;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct HudLiveState {
    pub active: bool,
    pub mode_kind: u8,
    pub title: String,
    pub level: u32,
}

#[derive(Clone, Debug, Default)]
pub struct HudMeta {
    pub enabled: bool,
    pub always_visible: bool,
    pub position: String,
    pub custom_xy: Option<(i32, i32)>,
    pub dark: bool,
    pub scheme: String,
    pub ready_lang: String,
}

static HUD_LIVE: OnceLock<Mutex<HudLiveState>> = OnceLock::new();
static PENDING_DRAG_SAVE: OnceLock<Mutex<Option<(i32, i32)>>> = OnceLock::new();
static PENDING_BTN_CLICK: AtomicBool = AtomicBool::new(false);

fn hud_live_lock() -> &'static Mutex<HudLiveState> {
    HUD_LIVE.get_or_init(|| Mutex::new(HudLiveState::default()))
}

fn drag_save_lock() -> &'static Mutex<Option<(i32, i32)>> {
    PENDING_DRAG_SAVE.get_or_init(|| Mutex::new(None))
}

pub fn update_hud_live(live: HudLiveState) {
    if let Ok(mut g) = hud_live_lock().lock() {
        *g = live;
    }
}

pub fn get_hud_live() -> HudLiveState {
    hud_live_lock().lock().map(|g| g.clone()).unwrap_or_default()
}

pub fn silent_cmd(prog: &str) -> Command {
    #[allow(unused_mut)]
    let mut c = Command::new(prog);
    #[cfg(windows)]
    c.creation_flags(CREATE_NO_WINDOW);
    c
}

#[cfg(windows)]
mod win_ffi {
    use super::{drag_save_lock, HudLiveState, HudMeta, PENDING_BTN_CLICK};
    use std::ffi::c_void;
    use std::mem::size_of;
    use std::ptr::{copy_nonoverlapping, null, null_mut};
    use std::sync::atomic::Ordering;
    use std::sync::{Mutex, OnceLock};
    use std::thread;
    use std::time::Duration;

    pub const MOD_ALT: u32 = 0x0001;
    pub const MOD_CONTROL: u32 = 0x0002;
    pub const MOD_SHIFT: u32 = 0x0004;
    pub const MOD_WIN: u32 = 0x0008;
    pub const MOD_NOREPEAT: u32 = 0x4000;
    pub const WM_HOTKEY: u32 = 0x0312;
    pub const WM_SETCURSOR: u32 = 0x0020;
    pub const WM_MOUSEACTIVATE: u32 = 0x0021;
    pub const WM_MOUSEMOVE: u32 = 0x0200;
    pub const WM_LBUTTONDOWN: u32 = 0x0201;
    pub const WM_LBUTTONUP: u32 = 0x0202;
    pub const WM_CAPTURECHANGED: u32 = 0x0215;
    pub const PM_REMOVE: u32 = 0x0001;

    const MA_NOACTIVATE: isize = 3;
    const WS_POPUP: u32 = 0x8000_0000;
    const WS_EX_TOPMOST: u32 = 0x0000_0008;
    const WS_EX_TOOLWINDOW: u32 = 0x0000_0080;
    const WS_EX_LAYERED: u32 = 0x0008_0000;
    const WS_EX_NOACTIVATE: u32 = 0x0800_0000;

    pub const SW_HIDE: i32 = 0;
    pub const SW_SHOWNOACTIVATE: i32 = 4;
    pub const SWP_NOSIZE: u32 = 0x0001;
    pub const SWP_NOZORDER: u32 = 0x0004;
    pub const SWP_NOACTIVATE: u32 = 0x0010;
    pub const SWP_SHOWWINDOW: u32 = 0x0040;
    const SPI_GETWORKAREA: u32 = 0x0030;
    const ULW_ALPHA: u32 = 0x0000_0002;
    const AC_SRC_OVER: u8 = 0x00;
    const AC_SRC_ALPHA: u8 = 0x01;
    const DT_SINGLELINE: u32 = 0x0020;
    const DT_VCENTER: u32 = 0x0004;
    const DT_LEFT: u32 = 0x0000;
    const TRANSPARENT: i32 = 1;
    const ANTIALIASED_QUALITY: u32 = 4;

    const INPUT_KEYBOARD: u32 = 1;
    const KEYEVENTF_KEYUP: u32 = 0x0002;
    const KEYEVENTF_UNICODE: u32 = 0x0004;
    const VK_CONTROL: u16 = 0x11;
    const VK_V: u16 = 0x56;
    const CF_UNICODETEXT: u32 = 13;
    const GMEM_MOVEABLE: u32 = 0x0002;

    pub const HUD_W: i32 = 270;
    pub const HUD_H: i32 = 54;
    const BTN_CX: f32 = 236.0;
    const BTN_CY: f32 = 24.5;
    const BTN_HIT_R: f32 = 20.0;

    #[derive(Default)]
    struct PointerState {
        dragging: bool,
        moved: bool,
        down_x: i32,
        down_y: i32,
        off_x: i32,
        off_y: i32,
        win_x: i32,
        win_y: i32,
    }

    static PTR: OnceLock<Mutex<PointerState>> = OnceLock::new();
    fn ptr_lock() -> &'static Mutex<PointerState> {
        PTR.get_or_init(|| Mutex::new(PointerState::default()))
    }

    #[repr(C)]
    #[derive(Copy, Clone, Default)]
    pub struct Point {
        pub x: i32,
        pub y: i32,
    }

    #[repr(C)]
    #[derive(Copy, Clone, Default)]
    pub struct Size {
        pub cx: i32,
        pub cy: i32,
    }

    #[repr(C)]
    #[derive(Copy, Clone, Default)]
    pub struct Rect {
        pub left: i32,
        pub top: i32,
        pub right: i32,
        pub bottom: i32,
    }

    #[repr(C)]
    #[derive(Copy, Clone)]
    struct BlendFunction {
        blend_op: u8,
        blend_flags: u8,
        source_constant_alpha: u8,
        alpha_format: u8,
    }

    #[repr(C)]
    struct BitmapInfoHeader {
        bi_size: u32,
        bi_width: i32,
        bi_height: i32,
        bi_planes: u16,
        bi_bit_count: u16,
        bi_compression: u32,
        bi_size_image: u32,
        bi_x_pels_per_meter: i32,
        bi_y_pels_per_meter: i32,
        bi_clr_used: u32,
        bi_clr_important: u32,
    }

    #[repr(C)]
    struct BitmapInfo {
        bmi_header: BitmapInfoHeader,
        bmi_colors: [u32; 1],
    }

    #[repr(C)]
    pub struct Msg {
        pub hwnd: *mut c_void,
        pub message: u32,
        pub w_param: usize,
        pub l_param: isize,
        pub time: u32,
        pub pt: Point,
    }

    impl Default for Msg {
        fn default() -> Self {
            Self {
                hwnd: null_mut(),
                message: 0,
                w_param: 0,
                l_param: 0,
                time: 0,
                pt: Point::default(),
            }
        }
    }

    #[repr(C)]
    struct WndClassExW {
        cb_size: u32,
        style: u32,
        lpfn_wnd_proc: unsafe extern "system" fn(*mut c_void, u32, usize, isize) -> isize,
        cb_cls_extra: i32,
        cb_wnd_extra: i32,
        h_instance: *mut c_void,
        h_icon: *mut c_void,
        h_cursor: *mut c_void,
        hbr_background: *mut c_void,
        lpsz_menu_name: *const u16,
        lpsz_class_name: *const u16,
        h_icon_sm: *mut c_void,
    }

    #[repr(C)]
    #[derive(Copy, Clone)]
    struct MouseInput {
        dx: i32,
        dy: i32,
        mouse_data: u32,
        dw_flags: u32,
        time: u32,
        dw_extra_info: usize,
    }

    #[repr(C)]
    #[derive(Copy, Clone)]
    struct KeybdInput {
        w_vk: u16,
        w_scan: u16,
        dw_flags: u32,
        time: u32,
        dw_extra_info: usize,
    }

    #[repr(C)]
    union InputUnion {
        _mi: MouseInput,
        ki: KeybdInput,
    }

    #[repr(C)]
    struct Input {
        r#type: u32,
        u: InputUnion,
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        pub fn RegisterHotKey(hwnd: *mut c_void, id: i32, fs_modifiers: u32, vk: u32) -> i32;
        pub fn UnregisterHotKey(hwnd: *mut c_void, id: i32) -> i32;
        pub fn PeekMessageW(msg: *mut Msg, hwnd: *mut c_void, min: u32, max: u32, remove: u32) -> i32;
        pub fn TranslateMessage(msg: *const Msg) -> i32;
        pub fn DispatchMessageW(msg: *const Msg) -> isize;
        fn SendInput(c_inputs: u32, p_inputs: *const Input, cb_size: i32) -> u32;
        fn OpenClipboard(hwnd: *mut c_void) -> i32;
        fn EmptyClipboard() -> i32;
        fn SetClipboardData(u_format: u32, h_mem: *mut c_void) -> *mut c_void;
        fn CloseClipboard() -> i32;
        fn RegisterClassExW(wc: *const WndClassExW) -> u16;
        fn CreateWindowExW(
            ex_style: u32, class_name: *const u16, window_name: *const u16, style: u32,
            x: i32, y: i32, w: i32, h: i32, parent: *mut c_void, menu: *mut c_void,
            instance: *mut c_void, param: *mut c_void,
        ) -> *mut c_void;
        pub fn ShowWindow(hwnd: *mut c_void, cmd: i32) -> i32;
        pub fn SetWindowPos(hwnd: *mut c_void, after: *mut c_void, x: i32, y: i32, cx: i32, cy: i32, flags: u32) -> i32;
        fn UpdateLayeredWindow(
            hwnd: *mut c_void, hdc_dst: *mut c_void, ppt_dst: *const Point, psize: *const Size,
            hdc_src: *mut c_void, ppt_src: *const Point, cr_key: u32, pblend: *const BlendFunction, dw_flags: u32,
        ) -> i32;
        fn GetDC(hwnd: *mut c_void) -> *mut c_void;
        fn ReleaseDC(hwnd: *mut c_void, hdc: *mut c_void) -> i32;
        fn DrawTextW(hdc: *mut c_void, text: *const u16, len: i32, rc: *mut Rect, fmt: u32) -> i32;
        fn DefWindowProcW(hwnd: *mut c_void, msg: u32, wp: usize, lp: isize) -> isize;
        fn SystemParametersInfoW(action: u32, param: u32, pv: *mut c_void, winini: u32) -> i32;
        fn GetCursorPos(pt: *mut Point) -> i32;
        fn ScreenToClient(hwnd: *mut c_void, pt: *mut Point) -> i32;
        fn GetWindowRect(hwnd: *mut c_void, rc: *mut Rect) -> i32;
        fn SetCapture(hwnd: *mut c_void) -> *mut c_void;
        fn ReleaseCapture() -> i32;
        fn LoadCursorW(inst: *mut c_void, name: *const u16) -> *mut c_void;
        fn SetCursor(hcur: *mut c_void) -> *mut c_void;
    }

    #[link(name = "gdi32")]
    unsafe extern "system" {
        fn CreateCompatibleDC(hdc: *mut c_void) -> *mut c_void;
        fn CreateDIBSection(
            hdc: *mut c_void, pbmi: *const BitmapInfo, usage: u32,
            ppv_bits: *mut *mut c_void, h_section: *mut c_void, offset: u32,
        ) -> *mut c_void;
        fn SelectObject(hdc: *mut c_void, obj: *mut c_void) -> *mut c_void;
        fn GdiFlush() -> i32;
        fn SetBkMode(hdc: *mut c_void, mode: i32) -> i32;
        fn SetTextColor(hdc: *mut c_void, color: u32) -> u32;
        fn CreateFontW(
            h: i32, w: i32, esc: i32, ori: i32, weight: i32,
            italic: u32, under: u32, strike: u32, charset: u32,
            out_p: u32, clip_p: u32, qual: u32, pitch: u32, face: *const u16,
        ) -> *mut c_void;
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn Beep(freq: u32, dur: u32) -> i32;
        fn GetModuleHandleW(name: *const u16) -> *mut c_void;
        fn GlobalAlloc(u_flags: u32, dw_bytes: usize) -> *mut c_void;
        fn GlobalLock(h_mem: *mut c_void) -> *mut c_void;
        fn GlobalUnlock(h_mem: *mut c_void) -> i32;
        fn GlobalFree(h_mem: *mut c_void) -> *mut c_void;
    }

    fn rgb_u32(r: u8, g: u8, b: u8) -> u32 {
        (r as u32) | ((g as u32) << 8) | ((b as u32) << 16)
    }

    fn hex_to_rgb_f32(hex: &str) -> [f32; 3] {
        let h = hex.trim_start_matches('#');
        if h.len() == 6 {
            let r = u8::from_str_radix(&h[0..2], 16).unwrap_or(34);
            let g = u8::from_str_radix(&h[2..4], 16).unwrap_or(197);
            let b = u8::from_str_radix(&h[4..6], 16).unwrap_or(94);
            return [r as f32, g as f32, b as f32];
        }
        [34.0, 197.0, 94.0]
    }

    fn hex_to_rgb_u32(hex: &str) -> u32 {
        let c = hex_to_rgb_f32(hex);
        rgb_u32(c[0] as u8, c[1] as u8, c[2] as u8)
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    #[inline]
    fn hit_button_xy(lx: f32, ly: f32) -> bool {
        ((lx - BTN_CX).powi(2) + (ly - BTN_CY).powi(2)).sqrt() <= BTN_HIT_R
    }

    fn is_over_button(hwnd: *mut c_void) -> bool {
        let mut pt = Point::default();
        unsafe {
            if GetCursorPos(&mut pt) == 0 || ScreenToClient(hwnd, &mut pt) == 0 {
                return false;
            }
        }
        hit_button_xy(pt.x as f32, pt.y as f32)
    }

    pub fn work_area() -> Rect {
        let mut wa = Rect { left: 0, top: 0, right: 1920, bottom: 1040 };
        unsafe {
            let _ = SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut wa as *mut Rect as *mut c_void, 0);
        }
        wa
    }

    pub fn clamp_pos(x: i32, y: i32) -> (i32, i32) {
        let wa = work_area();
        let nx = x.clamp(wa.left + 4, (wa.right - HUD_W - 4).max(wa.left + 4));
        let ny = y.clamp(wa.top + 4, (wa.bottom - HUD_H - 4).max(wa.top + 4));
        (nx, ny)
    }

    pub fn calc_hud_pos(pos_name: &str) -> (i32, i32) {
        let wa = work_area();
        let m = 20;
        match pos_name {
            "top-left" => (wa.left + m, wa.top + m),
            "top-right" => (wa.right - HUD_W - m, wa.top + m),
            "bottom-left" => (wa.left + m, wa.bottom - HUD_H - m),
            "bottom-right" => (wa.right - HUD_W - m, wa.bottom - HUD_H - m),
            _ => (wa.left + (wa.right - wa.left - HUD_W) / 2, wa.bottom - HUD_H - m),
        }
    }

    unsafe extern "system" fn hud_wnd_proc(hwnd: *mut c_void, msg: u32, wp: usize, lp: isize) -> isize {
        match msg {
            WM_MOUSEACTIVATE => MA_NOACTIVATE,
            WM_SETCURSOR => {
                unsafe {
                    let cur_id = if is_over_button(hwnd) { 32649usize } else { 32646usize };
                    let cur = LoadCursorW(null_mut(), cur_id as *const u16);
                    if !cur.is_null() {
                        SetCursor(cur);
                        return 1;
                    }
                }
                unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
            }
            WM_LBUTTONDOWN => {
                let lx = (lp as u32 & 0xFFFF) as i16 as f32;
                let ly = ((lp as u32 >> 16) & 0xFFFF) as i16 as f32;
                if hit_button_xy(lx, ly) || is_over_button(hwnd) {
                    PENDING_BTN_CLICK.store(true, Ordering::Relaxed);
                    return 0;
                }
                let mut pt = Point::default();
                let mut rc = Rect::default();
                unsafe {
                    GetCursorPos(&mut pt);
                    GetWindowRect(hwnd, &mut rc);
                    SetCapture(hwnd);
                }
                if let Ok(mut d) = ptr_lock().lock() {
                    d.dragging = true;
                    d.moved = false;
                    d.down_x = pt.x;
                    d.down_y = pt.y;
                    d.off_x = pt.x - rc.left;
                    d.off_y = pt.y - rc.top;
                    d.win_x = rc.left;
                    d.win_y = rc.top;
                }
                0
            }
            WM_MOUSEMOVE => {
                let move_to = if let Ok(mut d) = ptr_lock().lock() {
                    if d.dragging {
                        let mut pt = Point::default();
                        unsafe { GetCursorPos(&mut pt); }
                        if !d.moved && ((pt.x - d.down_x).abs() + (pt.y - d.down_y).abs() > 3) {
                            d.moved = true;
                        }
                        if d.moved {
                            let (nx, ny) = clamp_pos(pt.x - d.off_x, pt.y - d.off_y);
                            d.win_x = nx;
                            d.win_y = ny;
                            Some((nx, ny))
                        } else {
                            None
                        }
                    } else {
                        None
                    }
                } else {
                    None
                };
                if let Some((nx, ny)) = move_to {
                    unsafe {
                        SetWindowPos(hwnd, null_mut(), nx, ny, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
                    }
                }
                0
            }
            WM_LBUTTONUP | WM_CAPTURECHANGED => {
                let dragged = if let Ok(mut d) = ptr_lock().lock() {
                    if d.dragging {
                        d.dragging = false;
                        if d.moved { Some((d.win_x, d.win_y)) } else { None }
                    } else {
                        None
                    }
                } else {
                    None
                };
                if msg == WM_LBUTTONUP {
                    unsafe { ReleaseCapture(); }
                }
                if let Some((x, y)) = dragged {
                    if let Ok(mut s) = drag_save_lock().lock() {
                        *s = Some((x, y));
                    }
                }
                0
            }
            _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
        }
    }

    pub fn create_hud_window(init_x: i32, init_y: i32) -> *mut c_void {
        unsafe {
            let hinst = GetModuleHandleW(null());
            let cls = wide("GreenVoiceTauriHudClass");
            let wc = WndClassExW {
                cb_size: size_of::<WndClassExW>() as u32,
                style: 0,
                lpfn_wnd_proc: hud_wnd_proc,
                cb_cls_extra: 0,
                cb_wnd_extra: 0,
                h_instance: hinst,
                h_icon: null_mut(),
                h_cursor: LoadCursorW(null_mut(), 32646usize as *const u16),
                hbr_background: null_mut(),
                lpsz_menu_name: null(),
                lpsz_class_name: cls.as_ptr(),
                h_icon_sm: null_mut(),
            };
            RegisterClassExW(&wc);
            let title = wide("GreenVoiceHUD");
            CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED,
                cls.as_ptr(),
                title.as_ptr(),
                WS_POPUP,
                init_x,
                init_y,
                HUD_W,
                HUD_H,
                null_mut(),
                null_mut(),
                hinst,
                null_mut(),
            )
        }
    }

    pub struct HudRenderer {
        mem_dc: *mut c_void,
        bits: *mut u8,
        bars: [f32; 7],
        smooth_lvl: f32,
        phase: f32,
    }

    impl HudRenderer {
        pub fn new() -> Option<Self> {
            unsafe {
                let scr = GetDC(null_mut());
                let mem_dc = CreateCompatibleDC(scr);
                let bmi = BitmapInfo {
                    bmi_header: BitmapInfoHeader {
                        bi_size: size_of::<BitmapInfoHeader>() as u32,
                        bi_width: HUD_W,
                        bi_height: -HUD_H,
                        bi_planes: 1,
                        bi_bit_count: 32,
                        bi_compression: 0,
                        bi_size_image: 0,
                        bi_x_pels_per_meter: 0,
                        bi_y_pels_per_meter: 0,
                        bi_clr_used: 0,
                        bi_clr_important: 0,
                    },
                    bmi_colors: [0],
                };
                let mut bits_ptr: *mut c_void = null_mut();
                let bmp = CreateDIBSection(scr, &bmi, 0, &mut bits_ptr, null_mut(), 0);
                ReleaseDC(null_mut(), scr);
                if bmp.is_null() || bits_ptr.is_null() {
                    return None;
                }
                SelectObject(mem_dc, bmp);
                let face = wide("Segoe UI");
                let font = CreateFontW(
                    17, 0, 0, 0, 700, 0, 0, 0, 1, 0, 0, ANTIALIASED_QUALITY, 0, face.as_ptr(),
                );
                SelectObject(mem_dc, font);
                SetBkMode(mem_dc, TRANSPARENT);
                Some(Self {
                    mem_dc,
                    bits: bits_ptr as *mut u8,
                    bars: [4.5; 7],
                    smooth_lvl: 10.0,
                    phase: 0.0,
                })
            }
        }

        pub fn render_and_present(&mut self, hwnd: *mut c_void, live: &HudLiveState, meta: &HudMeta, master_alpha: u8) {
            let hover_btn = is_over_button(hwnd);
            if live.active {
                self.phase += 0.11;
                let target_lvl = (live.level as f32).clamp(6.0, 100.0);
                self.smooth_lvl += (target_lvl - self.smooth_lvl) * 0.25;
                let weights: [f32; 7] = [0.46, 0.78, 0.96, 1.00, 0.88, 0.70, 0.44];
                for i in 0..7 {
                    let wave = ((self.phase * 1.35 + i as f32 * 0.85).sin() * 0.5 + 0.5) * 0.42 + 0.58;
                    let idle = ((self.phase * 0.8 + i as f32 * 0.7).sin() * 0.5 + 0.5) * 2.4;
                    let target_h = (4.2 + (self.smooth_lvl / 100.0) * 18.0 * weights[i] * wave + idle).clamp(4.2, 22.0);
                    let rate = if target_h > self.bars[i] { 0.36 } else { 0.18 };
                    self.bars[i] += (target_h - self.bars[i]) * rate;
                }
            } else {
                self.smooth_lvl += (0.0 - self.smooth_lvl) * 0.2;
                for b in &mut self.bars {
                    *b += (4.0 - *b) * 0.22;
                }
            }

            let tok = gv_core::themes::resolve_tokens(&meta.scheme, meta.dark);
            let primary_rgb = hex_to_rgb_f32(tok.primary);
            let primary_dark_rgb = hex_to_rgb_f32(tok.primary_dark);
            let primary_ink_rgb = hex_to_rgb_f32(tok.primary_ink);
            let accent_rgb = hex_to_rgb_f32(tok.accent);
            let accent_ink_rgb = hex_to_rgb_f32(tok.accent_ink);
            let card_rgb = hex_to_rgb_f32(tok.card);
            let border_tok_rgb = hex_to_rgb_f32(tok.border);
            let shadow_tok_rgb = hex_to_rgb_f32(tok.shadow);
            let muted_rgb = hex_to_rgb_f32(tok.muted);
            let text_tok_u32 = hex_to_rgb_u32(tok.text);
            let primary_ink_u32 = hex_to_rgb_u32(tok.primary_ink);
            let accent_ink_u32 = hex_to_rgb_u32(tok.accent_ink);

            let (fill_c, border_c, shadow_c, text_rgb, bar_c, dot_c, grip_c) = if !live.active {
                (card_rgb, border_tok_rgb, shadow_tok_rgb, text_tok_u32, muted_rgb, primary_rgb, muted_rgb)
            } else {
                match (live.mode_kind, meta.dark) {
                    (0, false) => (primary_rgb, border_tok_rgb, shadow_tok_rgb, primary_ink_u32, primary_ink_rgb, [239.0, 68.0, 68.0], primary_ink_rgb),
                    (0, true) => (card_rgb, primary_rgb, shadow_tok_rgb, text_tok_u32, primary_rgb, [248.0, 113.0, 113.0], muted_rgb),
                    (_, false) => (accent_rgb, border_tok_rgb, shadow_tok_rgb, accent_ink_u32, accent_ink_rgb, primary_rgb, accent_ink_rgb),
                    (_, true) => (card_rgb, accent_rgb, shadow_tok_rgb, text_tok_u32, accent_rgb, primary_rgb, muted_rgb),
                }
            };

            let btn_fill = if live.active {
                if hover_btn { [248.0, 113.0, 113.0] } else { [239.0, 68.0, 68.0] }
            } else if hover_btn {
                primary_dark_rgb
            } else {
                primary_rgb
            };
            let btn_icon_c = if live.active { [255.0, 255.0, 255.0] } else { primary_ink_rgb };
            let btn_border_c = [17.0, 24.0, 39.0];

            let pulse = self.phase.sin() * 0.5 + 0.5;
            let w = HUD_W as usize;
            let h = HUD_H as usize;
            let pixels = unsafe { std::slice::from_raw_parts_mut(self.bits, w * h * 4) };

            #[inline]
            fn sd_round_rect(px: f32, py: f32, x0: f32, y0: f32, x1: f32, y1: f32, r: f32) -> f32 {
                let cx = (x0 + x1) * 0.5;
                let cy = (y0 + y1) * 0.5;
                let hx = (x1 - x0) * 0.5 - r;
                let hy = (y1 - y0) * 0.5 - r;
                let qx = (px - cx).abs() - hx;
                let qy = (py - cy).abs() - hy;
                let ox = qx.max(0.0);
                let oy = qy.max(0.0);
                (ox * ox + oy * oy).sqrt() + qx.max(qy).min(0.0) - r
            }

            #[inline]
            fn over(dst: &mut [f32; 4], col: [f32; 3], a: f32) {
                if a <= 0.002 {
                    return;
                }
                let inv = 1.0 - a;
                dst[0] = col[0] * a + dst[0] * inv;
                dst[1] = col[1] * a + dst[1] * inv;
                dst[2] = col[2] * a + dst[2] * inv;
                dst[3] = a + dst[3] * inv;
            }

            for y in 0..h {
                let py = y as f32 + 0.5;
                for x in 0..w {
                    let px = x as f32 + 0.5;
                    let mut p = [0.0f32; 4];

                    let d_sh = sd_round_rect(px, py, 6.0, 6.0, 265.0, 51.0, 22.5);
                    if d_sh < 2.0 {
                        let a_sh = ((1.2 - d_sh) / 2.6).clamp(0.0, 1.0) * 0.78;
                        over(&mut p, shadow_c, a_sh);
                    }

                    let d_out = sd_round_rect(px, py, 2.0, 2.0, 261.0, 47.0, 22.5);
                    if d_out < 1.2 {
                        let a_out = (0.6 - d_out).clamp(0.0, 1.0);
                        over(&mut p, border_c, a_out);

                        let d_in = sd_round_rect(px, py, 4.5, 4.5, 258.5, 44.5, 20.0);
                        if d_in < 1.2 {
                            let a_in = (0.6 - d_in).clamp(0.0, 1.0);
                            over(&mut p, fill_c, a_in);

                            if px >= 12.0 && px <= 26.0 && py >= 15.0 && py <= 34.0 {
                                for &gx in &[16.5f32, 21.0] {
                                    for &gy in &[19.0f32, 24.5, 30.0] {
                                        let dist = ((px - gx).powi(2) + (py - gy).powi(2)).sqrt() - 1.25;
                                        if dist < 1.0 {
                                            over(&mut p, grip_c, (0.5 - dist).clamp(0.0, 1.0) * 0.42);
                                        }
                                    }
                                }
                            }

                            let dx = px - 36.0;
                            let dy = py - 24.5;
                            let dr = (dx * dx + dy * dy).sqrt();
                            if live.active {
                                let halo_r = 6.2 + pulse * 4.4;
                                if dr < halo_r {
                                    let ha = ((1.0 - dr / halo_r).clamp(0.0, 1.0)) * (1.0 - pulse * 0.65) * 0.44;
                                    over(&mut p, dot_c, ha);
                                }
                            }
                            if dr < 6.8 {
                                over(&mut p, border_c, (5.8 - dr).clamp(0.0, 1.0));
                            }
                            if dr < 5.2 {
                                over(&mut p, dot_c, (4.3 - dr).clamp(0.0, 1.0));
                            }

                            if px >= 156.0 && px <= 212.0 {
                                let bar_alpha = if live.active { 1.0 } else { 0.45 };
                                for i in 0..7 {
                                    let bx = 161.5 + i as f32 * 7.2;
                                    let half_h = self.bars[i] * 0.5;
                                    let d_bar = sd_round_rect(px, py, bx - 1.9, 24.5 - half_h, bx + 1.9, 24.5 + half_h, 1.9);
                                    if d_bar < 1.0 {
                                        over(&mut p, bar_c, (0.5 - d_bar).clamp(0.0, 1.0) * bar_alpha);
                                    }
                                }
                            }

                            let bdx = px - BTN_CX;
                            let bdy = py - BTN_CY;
                            let bdr = (bdx * bdx + bdy * bdy).sqrt();
                            let r_out = if hover_btn { 16.6 } else { 15.8 };
                            if bdr < r_out + 1.0 {
                                over(&mut p, btn_border_c, (r_out - bdr).clamp(0.0, 1.0));
                            }
                            if bdr < r_out - 1.2 {
                                over(&mut p, btn_fill, (r_out - 2.2 - bdr).clamp(0.0, 1.0));

                                if live.active {
                                    let d_sq = sd_round_rect(px, py, BTN_CX - 4.8, BTN_CY - 4.8, BTN_CX + 4.8, BTN_CY + 4.8, 2.2);
                                    if d_sq < 1.0 {
                                        over(&mut p, btn_icon_c, (0.5 - d_sq).clamp(0.0, 1.0));
                                    }
                                } else {
                                    let d_cap = sd_round_rect(px, py, BTN_CX - 2.7, BTN_CY - 8.2, BTN_CX + 2.7, BTN_CY + 0.6, 2.7);
                                    let d_stem = sd_round_rect(px, py, BTN_CX - 0.9, BTN_CY + 3.2, BTN_CX + 0.9, BTN_CY + 7.2, 0.8);
                                    let d_base = sd_round_rect(px, py, BTN_CX - 3.6, BTN_CY + 6.4, BTN_CX + 3.6, BTN_CY + 8.1, 0.8);
                                    let mut d_mic = d_cap.min(d_stem).min(d_base);
                                    if py >= BTN_CY - 1.6 {
                                        let ar = (bdx * bdx + (py - (BTN_CY - 1.4)).powi(2)).sqrt();
                                        let d_arc = (ar - 5.1).abs() - 0.95;
                                        d_mic = d_mic.min(d_arc);
                                    }
                                    if d_mic < 1.0 {
                                        over(&mut p, btn_icon_c, (0.5 - d_mic).clamp(0.0, 1.0));
                                    }
                                }
                            }
                        }
                    }

                    let idx = (y * w + x) * 4;
                    let a_u8 = (p[3].clamp(0.0, 1.0) * 255.0).round() as u8;
                    pixels[idx] = p[2].clamp(0.0, 255.0).round() as u8;
                    pixels[idx + 1] = p[1].clamp(0.0, 255.0).round() as u8;
                    pixels[idx + 2] = p[0].clamp(0.0, 255.0).round() as u8;
                    pixels[idx + 3] = a_u8;
                }
            }

            let idle_label = format!("Ready · {}", meta.ready_lang.to_uppercase());
            let label = if live.active && !live.title.is_empty() {
                live.title.as_str()
            } else {
                idle_label.as_str()
            };
            let wtxt = wide(label);
            let mut rc = Rect { left: 48, top: 8, right: 154, bottom: 41 };
            unsafe {
                SetTextColor(self.mem_dc, text_rgb);
                DrawTextW(self.mem_dc, wtxt.as_ptr(), (wtxt.len() - 1) as i32, &mut rc, DT_LEFT | DT_VCENTER | DT_SINGLELINE);
                GdiFlush();
            }
            for y in 8..41 {
                for x in 48..154 {
                    pixels[(y * w + x) * 4 + 3] = 255;
                }
            }

            let size = Size { cx: HUD_W, cy: HUD_H };
            let pt_src = Point { x: 0, y: 0 };
            let blend = BlendFunction {
                blend_op: AC_SRC_OVER,
                blend_flags: 0,
                source_constant_alpha: master_alpha,
                alpha_format: AC_SRC_ALPHA,
            };
            unsafe {
                let scr = GetDC(null_mut());
                UpdateLayeredWindow(hwnd, scr, null(), &size, self.mem_dc, &pt_src, 0, &blend, ULW_ALPHA);
                ReleaseDC(null_mut(), scr);
            }
        }
    }

    pub fn beep_start() {
        thread::spawn(|| unsafe {
            let _ = Beep(880, 65);
            let _ = Beep(1175, 85);
        });
    }

    pub fn beep_stop() {
        thread::spawn(|| unsafe {
            let _ = Beep(660, 60);
            let _ = Beep(440, 95);
        });
    }

    pub fn type_unicode(text: &str) {
        let clean = text.replace('\r', "").replace('\n', " ");
        for unit in clean.encode_utf16() {
            let inputs = [
                Input {
                    r#type: INPUT_KEYBOARD,
                    u: InputUnion {
                        ki: KeybdInput { w_vk: 0, w_scan: unit, dw_flags: KEYEVENTF_UNICODE, time: 0, dw_extra_info: 0 },
                    },
                },
                Input {
                    r#type: INPUT_KEYBOARD,
                    u: InputUnion {
                        ki: KeybdInput {
                            w_vk: 0,
                            w_scan: unit,
                            dw_flags: KEYEVENTF_UNICODE | KEYEVENTF_KEYUP,
                            time: 0,
                            dw_extra_info: 0,
                        },
                    },
                },
            ];
            unsafe {
                let _ = SendInput(2, inputs.as_ptr(), size_of::<Input>() as i32);
            }
            thread::sleep(Duration::from_millis(2));
        }
    }

    /// Instant clipboard paste (CF_UNICODETEXT + Ctrl+V) for ultra-fast Persian dictation
    pub fn paste_unicode(text: &str) {
        let clean = text.replace('\r', "").replace('\n', " ");
        let w = wide(&clean);
        let bytes = w.len() * size_of::<u16>();
        let pasted = unsafe {
            if OpenClipboard(null_mut()) == 0 {
                false
            } else {
                let _ = EmptyClipboard();
                let hmem = GlobalAlloc(GMEM_MOVEABLE, bytes);
                let ok = if !hmem.is_null() {
                    let ptr = GlobalLock(hmem) as *mut u16;
                    if !ptr.is_null() {
                        copy_nonoverlapping(w.as_ptr(), ptr, w.len());
                        GlobalUnlock(hmem);
                        if SetClipboardData(CF_UNICODETEXT, hmem).is_null() {
                            GlobalFree(hmem);
                            false
                        } else {
                            true
                        }
                    } else {
                        GlobalFree(hmem);
                        false
                    }
                } else {
                    false
                };
                CloseClipboard();
                ok
            }
        };
        if !pasted {
            type_unicode(&clean);
            return;
        }
        thread::sleep(Duration::from_millis(12));
        let inputs = [
            Input {
                r#type: INPUT_KEYBOARD,
                u: InputUnion {
                    ki: KeybdInput { w_vk: VK_CONTROL, w_scan: 0, dw_flags: 0, time: 0, dw_extra_info: 0 },
                },
            },
            Input {
                r#type: INPUT_KEYBOARD,
                u: InputUnion {
                    ki: KeybdInput { w_vk: VK_V, w_scan: 0, dw_flags: 0, time: 0, dw_extra_info: 0 },
                },
            },
            Input {
                r#type: INPUT_KEYBOARD,
                u: InputUnion {
                    ki: KeybdInput { w_vk: VK_V, w_scan: 0, dw_flags: KEYEVENTF_KEYUP, time: 0, dw_extra_info: 0 },
                },
            },
            Input {
                r#type: INPUT_KEYBOARD,
                u: InputUnion {
                    ki: KeybdInput { w_vk: VK_CONTROL, w_scan: 0, dw_flags: KEYEVENTF_KEYUP, time: 0, dw_extra_info: 0 },
                },
            },
        ];
        unsafe {
            let _ = SendInput(4, inputs.as_ptr(), size_of::<Input>() as i32);
        }
    }
}

#[cfg(target_os = "macos")]
mod mac_ffi {
    use std::ffi::c_void;
    use std::io::Write;
    use std::process::{Command, Stdio};
    use std::thread;
    use std::time::Duration;

    const K_CG_EVENT_FLAG_MASK_COMMAND: u64 = 0x0010_0000;
    const K_VK_ANSI_V: u16 = 9;

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGEventCreateKeyboardEvent(source: *mut c_void, virtual_key: u16, key_down: bool) -> *mut c_void;
        fn CGEventKeyboardSetUnicodeString(event: *mut c_void, string_length: usize, unicode_string: *const u16);
        fn CGEventSetFlags(event: *mut c_void, flags: u64);
        fn CGEventPost(tap: u32, event: *mut c_void);
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFRelease(cf: *mut c_void);
    }

    pub fn type_unicode(text: &str) {
        let clean = text.replace('\r', "").replace('\n', " ");
        let utf16: Vec<u16> = clean.encode_utf16().collect();
        for chunk in utf16.chunks(16) {
            unsafe {
                let down = CGEventCreateKeyboardEvent(std::ptr::null_mut(), 0, true);
                if !down.is_null() {
                    CGEventKeyboardSetUnicodeString(down, chunk.len(), chunk.as_ptr());
                    CGEventPost(0, down);
                    CFRelease(down);
                }
                let up = CGEventCreateKeyboardEvent(std::ptr::null_mut(), 0, false);
                if !up.is_null() {
                    CGEventKeyboardSetUnicodeString(up, chunk.len(), chunk.as_ptr());
                    CGEventPost(0, up);
                    CFRelease(up);
                }
            }
            thread::sleep(Duration::from_millis(4));
        }
    }

    pub fn paste_unicode(text: &str) {
        let clean = text.replace('\r', "").replace('\n', " ");
        let ok = Command::new("pbcopy")
            .stdin(Stdio::piped())
            .spawn()
            .and_then(|mut child| {
                if let Some(mut stdin) = child.stdin.take() {
                    stdin.write_all(clean.as_bytes())?;
                }
                child.wait()
            })
            .is_ok_and(|s| s.success());
        if !ok {
            type_unicode(&clean);
            return;
        }
        thread::sleep(Duration::from_millis(14));
        unsafe {
            let down = CGEventCreateKeyboardEvent(std::ptr::null_mut(), K_VK_ANSI_V, true);
            if !down.is_null() {
                CGEventSetFlags(down, K_CG_EVENT_FLAG_MASK_COMMAND);
                CGEventPost(0, down);
                CFRelease(down);
            }
            let up = CGEventCreateKeyboardEvent(std::ptr::null_mut(), K_VK_ANSI_V, false);
            if !up.is_null() {
                CGEventSetFlags(up, K_CG_EVENT_FLAG_MASK_COMMAND);
                CGEventPost(0, up);
                CFRelease(up);
            }
        }
    }

    pub fn beep_start() {
        thread::spawn(|| {
            let _ = Command::new("afplay").arg("/System/Library/Sounds/Pop.aiff").spawn();
        });
    }

    pub fn beep_stop() {
        thread::spawn(|| {
            let _ = Command::new("afplay").arg("/System/Library/Sounds/Bottle.aiff").spawn();
        });
    }

    pub fn open_privacy_pane(kind: &str) {
        let url = match kind {
            "screen" => "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture",
            "mic" => "x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone",
            _ => "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility",
        };
        let _ = Command::new("open").arg(url).spawn();
    }
}

pub fn beep_start() {
    #[cfg(windows)]
    win_ffi::beep_start();
    #[cfg(target_os = "macos")]
    mac_ffi::beep_start();
}

pub fn beep_stop() {
    #[cfg(windows)]
    win_ffi::beep_stop();
    #[cfg(target_os = "macos")]
    mac_ffi::beep_stop();
}

pub fn insert_text(text: &str, paste_mode: bool) {
    if paste_mode {
        #[cfg(windows)]
        win_ffi::paste_unicode(text);
        #[cfg(target_os = "macos")]
        mac_ffi::paste_unicode(text);
    } else {
        #[cfg(windows)]
        win_ffi::type_unicode(text);
        #[cfg(target_os = "macos")]
        mac_ffi::type_unicode(text);
    }
}

pub fn open_macos_privacy_pane(kind: &str) {
    #[cfg(target_os = "macos")]
    mac_ffi::open_privacy_pane(kind);
    #[cfg(not(target_os = "macos"))]
    let _ = kind;
}

#[cfg(windows)]
fn parse_hotkey(raw: &str) -> Option<(u32, u32)> {
    let s = raw.trim().to_ascii_lowercase();
    if s.is_empty() || s == "off" || s == "none" {
        return None;
    }
    let mut mods: u32 = win_ffi::MOD_NOREPEAT;
    let mut vk: Option<u32> = None;

    for part in s.split('+').map(|x| x.trim()).filter(|x| !x.is_empty()) {
        match part {
            "ctrl" | "control" => mods |= win_ffi::MOD_CONTROL,
            "alt" => mods |= win_ffi::MOD_ALT,
            "shift" => mods |= win_ffi::MOD_SHIFT,
            "win" | "meta" | "super" => mods |= win_ffi::MOD_WIN,
            "space" => vk = Some(0x20),
            "tab" => vk = Some(0x09),
            "enter" | "return" => vk = Some(0x0D),
            "backspace" => vk = Some(0x08),
            "insert" | "ins" => vk = Some(0x2D),
            "delete" | "del" => vk = Some(0x2E),
            "home" => vk = Some(0x24),
            "end" => vk = Some(0x23),
            "pageup" | "pgup" => vk = Some(0x21),
            "pagedown" | "pgdn" => vk = Some(0x22),
            "up" | "arrowup" => vk = Some(0x26),
            "down" | "arrowdown" => vk = Some(0x28),
            "left" | "arrowleft" => vk = Some(0x25),
            "right" | "arrowright" => vk = Some(0x27),
            "backquote" | "`" => vk = Some(0xC0),
            "minus" | "-" => vk = Some(0xBD),
            "equal" | "=" => vk = Some(0xBB),
            "bracketleft" | "[" => vk = Some(0xDB),
            "bracketright" | "]" => vk = Some(0xDD),
            "semicolon" | ";" => vk = Some(0xBA),
            "quote" | "'" => vk = Some(0xDE),
            "comma" | "," => vk = Some(0xBC),
            "period" | "." => vk = Some(0xBE),
            "slash" | "/" => vk = Some(0xBF),
            "backslash" | "\\" => vk = Some(0xDC),
            "pause" => vk = Some(0x13),
            k if k.starts_with('f') && k.len() <= 3 => {
                if let Ok(n) = k[1..].parse::<u32>() {
                    if (1..=12).contains(&n) {
                        vk = Some(0x6F + n);
                    }
                }
            }
            k if k.starts_with("numpad") && k.len() == 7 => {
                if let Ok(n) = k[6..].parse::<u32>() {
                    if n <= 9 {
                        vk = Some(0x60 + n);
                    }
                }
            }
            k if k.len() == 1 => {
                let b = k.as_bytes()[0];
                if b.is_ascii_alphabetic() {
                    vk = Some(b.to_ascii_uppercase() as u32);
                } else if b.is_ascii_digit() {
                    vk = Some(b as u32);
                }
            }
            _ => {}
        }
    }
    vk.map(|v| (mods, v))
}

pub fn spawn_platform_thread<FGetHk, FSetHk, FMeta, FPress, FToggle, FMove>(
    hotkey_gen: Arc<AtomicU64>,
    hud_pos_gen: Arc<AtomicU64>,
    get_hotkey: FGetHk,
    set_hotkey_ok: FSetHk,
    get_hud_meta: FMeta,
    on_hotkey_press: FPress,
    on_hud_toggle: FToggle,
    on_hud_moved: FMove,
) where
    FGetHk: Fn() -> (String, bool) + Send + 'static,
    FSetHk: Fn(bool) + Send + 'static,
    FMeta: Fn() -> HudMeta + Send + 'static,
    FPress: Fn() + Send + 'static,
    FToggle: Fn() + Send + 'static,
    FMove: Fn(i32, i32) + Send + 'static,
{
    #[cfg(windows)]
    thread::spawn(move || {
        use std::ffi::c_void;
        use std::ptr::null_mut;

        const HK_ID: i32 = 1;
        let init_meta = get_hud_meta();
        let mut cur_xy = init_meta
            .custom_xy
            .map(|(x, y)| win_ffi::clamp_pos(x, y))
            .unwrap_or_else(|| win_ffi::calc_hud_pos(&init_meta.position));
        let hwnd = win_ffi::create_hud_window(cur_xy.0, cur_xy.1);
        let mut renderer = win_ffi::HudRenderer::new();

        let mut applied_hk_gen = u64::MAX;
        let mut applied_pos_gen = hud_pos_gen.load(Ordering::Relaxed);
        let mut is_registered = false;
        let mut is_shown = false;
        let mut cur_alpha: f32 = 0.0;

        loop {
            let cur_hk_gen = hotkey_gen.load(Ordering::Relaxed);
            if cur_hk_gen != applied_hk_gen {
                if is_registered {
                    unsafe { let _ = win_ffi::UnregisterHotKey(null_mut(), HK_ID); }
                    is_registered = false;
                }
                let (hk_name, enabled) = get_hotkey();
                let ok = if enabled {
                    if let Some((mods, vk)) = parse_hotkey(&hk_name) {
                        let r = unsafe { win_ffi::RegisterHotKey(null_mut(), HK_ID, mods, vk) != 0 };
                        is_registered = r;
                        r
                    } else {
                        true
                    }
                } else {
                    true
                };
                set_hotkey_ok(ok);
                applied_hk_gen = cur_hk_gen;
            }

            let mut msg = win_ffi::Msg::default();
            let mut hk_fired = false;
            unsafe {
                while win_ffi::PeekMessageW(&mut msg, null_mut(), 0, 0, win_ffi::PM_REMOVE) != 0 {
                    if msg.message == win_ffi::WM_HOTKEY && msg.w_param == HK_ID as usize {
                        hk_fired = true;
                    } else {
                        win_ffi::TranslateMessage(&msg);
                        win_ffi::DispatchMessageW(&msg);
                    }
                }
            }
            if hk_fired {
                on_hotkey_press();
            }
            if PENDING_BTN_CLICK.swap(false, Ordering::Relaxed) {
                on_hud_toggle();
            }

            if let Some((mx, my)) = drag_save_lock().lock().ok().and_then(|mut g| g.take()) {
                cur_xy = (mx, my);
                on_hud_moved(mx, my);
            }

            let meta = get_hud_meta();
            let live = hud_live_lock().lock().map(|g| g.clone()).unwrap_or_default();

            let cur_pos_gen = hud_pos_gen.load(Ordering::Relaxed);
            if cur_pos_gen != applied_pos_gen {
                cur_xy = meta
                    .custom_xy
                    .map(|(x, y)| win_ffi::clamp_pos(x, y))
                    .unwrap_or_else(|| win_ffi::calc_hud_pos(&meta.position));
                if !hwnd.is_null() {
                    unsafe {
                        win_ffi::SetWindowPos(
                            hwnd,
                            (-1isize) as *mut c_void,
                            cur_xy.0,
                            cur_xy.1,
                            win_ffi::HUD_W,
                            win_ffi::HUD_H,
                            win_ffi::SWP_NOACTIVATE,
                        );
                    }
                }
                applied_pos_gen = cur_pos_gen;
            }

            let should_show = meta.enabled && (live.active || meta.always_visible);
            if !hwnd.is_null() {
                let target_alpha = if should_show { 255.0 } else { 0.0 };
                if target_alpha > cur_alpha {
                    cur_alpha = (cur_alpha + 32.0).min(255.0);
                } else if target_alpha < cur_alpha {
                    cur_alpha = (cur_alpha - 36.0).max(0.0);
                }

                if should_show && !is_shown {
                    unsafe {
                        win_ffi::SetWindowPos(
                            hwnd,
                            (-1isize) as *mut c_void,
                            cur_xy.0,
                            cur_xy.1,
                            win_ffi::HUD_W,
                            win_ffi::HUD_H,
                            win_ffi::SWP_NOACTIVATE | win_ffi::SWP_SHOWWINDOW,
                        );
                        win_ffi::ShowWindow(hwnd, win_ffi::SW_SHOWNOACTIVATE);
                    }
                    is_shown = true;
                }

                if cur_alpha > 0.5 {
                    if let Some(ref mut r) = renderer {
                        r.render_and_present(hwnd, &live, &meta, cur_alpha.round() as u8);
                    }
                } else if is_shown {
                    unsafe { win_ffi::ShowWindow(hwnd, win_ffi::SW_HIDE); }
                    is_shown = false;
                }
            }

            let sleep_ms = if live.active || (cur_alpha > 0.5 && cur_alpha < 254.5) {
                16
            } else if is_shown {
                40
            } else {
                55
            };
            thread::sleep(Duration::from_millis(sleep_ms));
        }
    });

    #[cfg(not(windows))]
    {
        let _ = (hotkey_gen, hud_pos_gen, get_hotkey, get_hud_meta, on_hotkey_press, on_hud_toggle, on_hud_moved);
        set_hotkey_ok(true);
    }
}

pub fn reveal_in_explorer(path: &str) {
    if path.is_empty() {
        return;
    }
    #[cfg(windows)]
    {
        let p = Path::new(path);
        if p.is_dir() {
            let _ = Command::new("explorer").arg(path).spawn();
        } else {
            let _ = Command::new("explorer").arg(format!("/select,{path}")).spawn();
        }
    }
    #[cfg(target_os = "macos")]
    {
        let p = Path::new(path);
        if p.is_dir() {
            let _ = Command::new("open").arg(path).spawn();
        } else {
            let _ = Command::new("open").args(["-R", path]).spawn();
        }
    }
}

pub fn open_file_default(path: &str) {
    if path.is_empty() {
        return;
    }
    #[cfg(windows)]
    let _ = Command::new("cmd").args(["/C", "start", "", path]).spawn();
    #[cfg(target_os = "macos")]
    let _ = Command::new("open").arg(path).spawn();
}

pub fn to_tauri_shortcut(raw: &str) -> Option<String> {
    let s = raw.trim().to_ascii_lowercase();
    if s.is_empty() || s == "off" || s == "none" {
        return None;
    }
    let mut parts: Vec<String> = Vec::new();
    for p in s.split('+').map(|x| x.trim()).filter(|x| !x.is_empty()) {
        let mapped = match p {
            "ctrl" | "control" => "Control".to_string(),
            "alt" => "Alt".to_string(),
            "shift" => "Shift".to_string(),
            "win" | "meta" | "super" | "cmd" => "Super".to_string(),
            "space" => "Space".to_string(),
            "tab" => "Tab".to_string(),
            "enter" | "return" => "Enter".to_string(),
            "backspace" => "Backspace".to_string(),
            "insert" | "ins" => "Insert".to_string(),
            "delete" | "del" => "Delete".to_string(),
            "home" => "Home".to_string(),
            "end" => "End".to_string(),
            "pageup" | "pgup" => "PageUp".to_string(),
            "pagedown" | "pgdn" => "PageDown".to_string(),
            "up" | "arrowup" => "ArrowUp".to_string(),
            "down" | "arrowdown" => "ArrowDown".to_string(),
            "left" | "arrowleft" => "ArrowLeft".to_string(),
            "right" | "arrowright" => "ArrowRight".to_string(),
            "backquote" | "`" => "Backquote".to_string(),
            "minus" | "-" => "Minus".to_string(),
            "equal" | "=" => "Equal".to_string(),
            "bracketleft" | "[" => "BracketLeft".to_string(),
            "bracketright" | "]" => "BracketRight".to_string(),
            "semicolon" | ";" => "Semicolon".to_string(),
            "quote" | "'" => "Quote".to_string(),
            "comma" | "," => "Comma".to_string(),
            "period" | "." => "Period".to_string(),
            "slash" | "/" => "Slash".to_string(),
            "backslash" | "\\" => "Backslash".to_string(),
            "pause" => "Pause".to_string(),
            k if k.starts_with('f') && k.len() <= 3 => k.to_ascii_uppercase(),
            k if k.len() == 1 => k.to_ascii_uppercase(),
            other => other.to_string(),
        };
        parts.push(mapped);
    }
    if parts.is_empty() { None } else { Some(parts.join("+")) }
}