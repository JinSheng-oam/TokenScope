use super::{
    data::{
        read_db_revisions, refresh_activity_only, refresh_full, refresh_quotas_only,
        WidgetStoreCache, WidgetTelemetrySnapshot,
    },
    layout::{
        compute_taskbar_origin, default_floating_origin, is_rect_fullscreen, is_taskbar_collapsed,
        snap_and_clamp_floating, PxPoint, PxRect, PxSize,
    },
    render::{
        clear_surface_cache, measure_floating_size, measure_taskbar_size, render_floating,
        render_taskbar, render_taskbar_gdi, GdiplusShutdown, GdiplusStartup, GdiplusStartupInput,
        Hwnd, Point, RenderFrame,
    },
    update_config_in_place, update_floating_position, update_floating_scale, FloatingLayout,
    FloatingWidgetConfig, WidgetBackdrop, WidgetClickAction, WidgetThemeMode, WidgetsConfig,
};
use crate::{lifecycle::show_or_create_main_window, settings};
use std::{
    cell::RefCell,
    ffi::c_void,
    ptr,
    sync::{
        atomic::{AtomicBool, AtomicIsize, AtomicU8, Ordering},
        Condvar, Mutex, OnceLock,
    },
    thread,
    time::Duration,
};
use tauri::AppHandle;

const WM_DESTROY: u32 = 0x0002;
const WM_PAINT: u32 = 0x000F;
const WM_ERASEBKGND: u32 = 0x0014;
const WM_TIMER: u32 = 0x0113;
const WM_SETTINGCHANGE: u32 = 0x001A;
const WM_DISPLAYCHANGE: u32 = 0x007E;
const WM_DPICHANGED: u32 = 0x02E0;
const WM_MOUSEMOVE: u32 = 0x0200;
const WM_LBUTTONDOWN: u32 = 0x0201;
const WM_LBUTTONUP: u32 = 0x0202;
const WM_LBUTTONDBLCLK: u32 = 0x0203;
const WM_RBUTTONUP: u32 = 0x0205;
const WM_MOUSELEAVE: u32 = 0x02A3;
const WM_CAPTURECHANGED: u32 = 0x0215;
const WM_SETCURSOR: u32 = 0x0020;
const WM_WINDOWPOSCHANGING: u32 = 0x0046;
const WM_SYSCOMMAND: u32 = 0x0112;
const WM_NULL: u32 = 0x0000;

const WM_APP_APPLY: u32 = 0x8101;
const WM_APP_THEME: u32 = 0x8102;
const WM_APP_DATA: u32 = 0x8103;
const WM_APP_SHUTDOWN: u32 = 0x8104;
const WM_APP_RAISE_TASKBAR: u32 = 0x8105;
const WM_APP_RECONCILE_EMBED: u32 = 0x8106;

const SC_MINIMIZE: usize = 0xF020;
const EVENT_SYSTEM_FOREGROUND: u32 = 0x0003;
const EVENT_SYSTEM_MINIMIZESTART: u32 = 0x0016;
const EVENT_SYSTEM_MINIMIZEEND: u32 = 0x0017;
const WINEVENT_OUTOFCONTEXT: u32 = 0x0000;
const WINEVENT_SKIPOWNPROCESS: u32 = 0x0002;
const GW_HWNDPREV: u32 = 3;

const TIMER_TICK_ID: usize = 41;
const TIMER_TICK_MS: u32 = 1_000;
const TIMER_ZORDER_ID: usize = 42;
const TIMER_ZORDER_MS: u32 = 60;

const CS_DBLCLKS: u32 = 0x0008;
const WS_POPUP: u32 = 0x8000_0000;
const WS_CHILD: u32 = 0x4000_0000;
const WS_CLIPSIBLINGS: u32 = 0x0400_0000;
const WS_EX_TOPMOST: u32 = 0x0000_0008;
const WS_EX_TRANSPARENT: u32 = 0x0000_0020;
const WS_EX_TOOLWINDOW: u32 = 0x0000_0080;
const WS_EX_LAYERED: u32 = 0x0008_0000;
const WS_EX_NOACTIVATE: u32 = 0x0800_0000;
const LWA_ALPHA: u32 = 0x0000_0002;

const SW_HIDE: i32 = 0;
const SW_SHOWNA: i32 = 8;

const HWND_TOP: Hwnd = 0;
const HWND_BOTTOM: Hwnd = 1;
const HWND_TOPMOST: Hwnd = -1;
const HWND_NOTOPMOST: Hwnd = -2;
const HWND_MESSAGE: Hwnd = -3;
const SWP_NOSIZE: u32 = 0x0001;
const SWP_NOMOVE: u32 = 0x0002;
const SWP_NOZORDER: u32 = 0x0004;
const SWP_NOACTIVATE: u32 = 0x0010;
const SWP_FRAMECHANGED: u32 = 0x0020;
const SWP_HIDEWINDOW: u32 = 0x0080;

const GWL_STYLE: i32 = -16;
const GWL_EXSTYLE: i32 = -20;
const GWLP_HWNDPARENT: i32 = -8;
const MONITOR_DEFAULTTONEAREST: u32 = 0x0000_0002;
const TME_LEAVE: u32 = 0x0000_0002;

const MF_STRING: u32 = 0x0000;
const MF_CHECKED: u32 = 0x0008;
const MF_SEPARATOR: u32 = 0x0800;
const TPM_RIGHTBUTTON: u32 = 0x0002;
const TPM_RETURNCMD: u32 = 0x0100;
const TPM_NONOTIFY: u32 = 0x0080;

const MENU_OPEN_MAIN: usize = 1001;
const MENU_REFRESH: usize = 1002;
const MENU_TOGGLE_FLOATING: usize = 1003;
const MENU_TOGGLE_TASKBAR: usize = 1004;
const MENU_LAYOUT_COMPACT: usize = 1010;
const MENU_LAYOUT_STANDARD: usize = 1011;
const MENU_LAYOUT_MINIMAL: usize = 1012;
const MENU_TOGGLE_TOPMOST: usize = 1020;
const MENU_TOGGLE_LOCK: usize = 1021;
const MENU_TOGGLE_CLICK_THROUGH: usize = 1022;
const MENU_TOGGLE_PIN_DESKTOP: usize = 1023;
const MENU_HIDE_SELF: usize = 1030;

const QUNS_RUNNING_D3D_FULL_SCREEN: i32 = 3;
const QUNS_PRESENTATION_MODE: i32 = 4;

const WCA_ACCENT_POLICY: u32 = 19;
const ACCENT_DISABLED: u32 = 0;
const ACCENT_ENABLE_BLURBEHIND: u32 = 3;
const ACCENT_ENABLE_ACRYLICBLURBEHIND: u32 = 4;

const DWMWA_NCRENDERING_POLICY: u32 = 2;
const DWMWA_USE_IMMERSIVE_DARK_MODE: u32 = 20;
const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;
const DWMWA_BORDER_COLOR: u32 = 34;
const DWMWA_SYSTEMBACKDROP_TYPE: u32 = 38;
const DWMNCRP_USEWINDOWSTYLE: u32 = 0;
const DWMNCRP_DISABLED: u32 = 1;
const DWMWCP_DEFAULT: u32 = 0;
const DWMWCP_DONOTROUND: u32 = 1;
const DWMWCP_ROUND: u32 = 2;
const DWMWCP_ROUNDSMALL: u32 = 3;
const DWMWA_COLOR_NONE: u32 = 0xFFFF_FFFE;
const DWMWA_COLOR_DEFAULT: u32 = 0xFFFF_FFFF;
const DWMSBT_NONE: u32 = 1;

#[repr(C)]
struct AccentPolicy {
    accent_state: u32,
    accent_flags: u32,
    gradient_color: u32,
    animation_id: u32,
}

#[repr(C)]
struct WindowCompositionAttribData {
    attrib: u32,
    pv_data: *mut c_void,
    cb_data: usize,
}

type SetWindowCompositionAttributeFn =
    unsafe extern "system" fn(Hwnd, *mut WindowCompositionAttribData) -> i32;

type Wparam = usize;
type Lparam = isize;
type Lresult = isize;
type Hinstance = isize;
type Hmonitor = isize;
type Hmenu = isize;
type Hwineventhook = isize;

#[repr(C)]
struct WindowPos {
    hwnd: Hwnd,
    hwnd_insert_after: Hwnd,
    x: i32,
    y: i32,
    cx: i32,
    cy: i32,
    flags: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Rect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

impl From<Rect> for PxRect {
    fn from(r: Rect) -> Self {
        Self {
            left: r.left,
            top: r.top,
            right: r.right,
            bottom: r.bottom,
        }
    }
}

#[repr(C)]
struct MonitorInfo {
    cb_size: u32,
    rc_monitor: Rect,
    rc_work: Rect,
    dw_flags: u32,
}

#[repr(C)]
struct TrackMouseEvent {
    cb_size: u32,
    dw_flags: u32,
    hwnd_track: Hwnd,
    dw_hover_time: u32,
}

#[repr(C)]
struct WndClassExW {
    cb_size: u32,
    style: u32,
    lpfn_wnd_proc: Option<unsafe extern "system" fn(Hwnd, u32, Wparam, Lparam) -> Lresult>,
    cb_cls_extra: i32,
    cb_wnd_extra: i32,
    h_instance: Hinstance,
    h_icon: isize,
    h_cursor: isize,
    hbr_background: isize,
    lpsz_menu_name: *const u16,
    lpsz_class_name: *const u16,
    h_icon_sm: isize,
}

#[repr(C)]
struct Msg {
    hwnd: Hwnd,
    message: u32,
    w_param: Wparam,
    l_param: Lparam,
    time: u32,
    pt: Point,
}

#[repr(C)]
struct PaintStruct {
    hdc: isize,
    f_erase: i32,
    rc_paint: Rect,
    f_restore: i32,
    f_inc_update: i32,
    rgb_reserved: [u8; 32],
}

#[link(name = "user32")]
extern "system" {
    fn RegisterClassExW(lpwcx: *const WndClassExW) -> u16;
    fn RegisterWindowMessageW(lp_string: *const u16) -> u32;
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
        h_menu: isize,
        h_instance: Hinstance,
        lp_param: *mut c_void,
    ) -> Hwnd;
    fn DestroyWindow(h_wnd: Hwnd) -> i32;
    fn DefWindowProcW(h_wnd: Hwnd, msg: u32, w_param: Wparam, l_param: Lparam) -> Lresult;
    fn PostMessageW(h_wnd: Hwnd, msg: u32, w_param: Wparam, l_param: Lparam) -> i32;
    fn GetMessageW(lp_msg: *mut Msg, h_wnd: Hwnd, min: u32, max: u32) -> i32;
    fn TranslateMessage(lp_msg: *const Msg) -> i32;
    fn DispatchMessageW(lp_msg: *const Msg) -> Lresult;
    fn SetTimer(h_wnd: Hwnd, n_id_event: usize, u_elapse: u32, lp_timer_func: isize) -> usize;
    fn KillTimer(h_wnd: Hwnd, u_id_event: usize) -> i32;
    fn ShowWindow(h_wnd: Hwnd, n_cmd_show: i32) -> i32;
    fn SetWindowPos(
        h_wnd: Hwnd,
        h_wnd_insert_after: Hwnd,
        x: i32,
        y: i32,
        cx: i32,
        cy: i32,
        u_flags: u32,
    ) -> i32;
    fn GetWindowRect(h_wnd: Hwnd, lp_rect: *mut Rect) -> i32;
    fn GetWindow(h_wnd: Hwnd, u_cmd: u32) -> Hwnd;
    fn GetParent(h_wnd: Hwnd) -> Hwnd;
    fn SetParent(h_wnd_child: Hwnd, h_wnd_new_parent: Hwnd) -> Hwnd;
    fn ScreenToClient(h_wnd: Hwnd, lp_point: *mut Point) -> i32;
    fn BeginPaint(h_wnd: Hwnd, lp_paint: *mut PaintStruct) -> isize;
    fn EndPaint(h_wnd: Hwnd, lp_paint: *const PaintStruct) -> i32;
    fn InvalidateRect(h_wnd: Hwnd, lp_rect: *const Rect, b_erase: i32) -> i32;
    fn SetLayeredWindowAttributes(h_wnd: Hwnd, cr_key: u32, b_alpha: u8, dw_flags: u32) -> i32;
    fn SetWindowRgn(h_wnd: Hwnd, h_rgn: isize, b_redraw: i32) -> i32;
    fn GetWindowLongW(h_wnd: Hwnd, n_index: i32) -> i32;
    fn SetWindowLongW(h_wnd: Hwnd, n_index: i32, dw_new_long: i32) -> i32;
    #[cfg(target_pointer_width = "64")]
    fn GetWindowLongPtrW(h_wnd: Hwnd, n_index: i32) -> isize;
    #[cfg(target_pointer_width = "64")]
    fn SetWindowLongPtrW(h_wnd: Hwnd, n_index: i32, dw_new_long: isize) -> isize;
    fn FindWindowW(lp_class_name: *const u16, lp_window_name: *const u16) -> Hwnd;
    fn FindWindowExW(
        h_wnd_parent: Hwnd,
        h_wnd_child_after: Hwnd,
        lpsz_class: *const u16,
        lpsz_window: *const u16,
    ) -> Hwnd;
    fn GetForegroundWindow() -> Hwnd;
    fn GetClassNameW(h_wnd: Hwnd, lp_class_name: *mut u16, n_max_count: i32) -> i32;
    fn MonitorFromWindow(h_wnd: Hwnd, dw_flags: u32) -> Hmonitor;
    fn GetMonitorInfoW(h_monitor: Hmonitor, lpmi: *mut MonitorInfo) -> i32;
    fn EnumDisplayMonitors(
        hdc: isize,
        lprc_clip: *const Rect,
        lpfn_enum: unsafe extern "system" fn(Hmonitor, isize, *mut Rect, Lparam) -> i32,
        dw_data: Lparam,
    ) -> i32;
    fn GetDpiForWindow(hwnd: Hwnd) -> u32;
    fn GetCursorPos(lp_point: *mut Point) -> i32;
    fn SetCapture(h_wnd: Hwnd) -> Hwnd;
    fn ReleaseCapture() -> i32;
    fn SetForegroundWindow(h_wnd: Hwnd) -> i32;
    fn TrackMouseEvent(lp_event_track: *mut TrackMouseEvent) -> i32;
    fn CreatePopupMenu() -> Hmenu;
    fn DestroyMenu(h_menu: Hmenu) -> i32;
    fn AppendMenuW(
        h_menu: Hmenu,
        u_flags: u32,
        u_id_new_item: usize,
        lp_new_item: *const u16,
    ) -> i32;
    fn TrackPopupMenu(
        h_menu: Hmenu,
        u_flags: u32,
        x: i32,
        y: i32,
        n_reserved: i32,
        h_wnd: Hwnd,
        prc_rect: *const Rect,
    ) -> i32;
    fn PostQuitMessage(n_exit_code: i32);
    fn LoadCursorW(h_instance: Hinstance, lp_cursor_name: *const u16) -> isize;
    fn SetCursor(h_cursor: isize) -> isize;
    fn SetWinEventHook(
        event_min: u32,
        event_max: u32,
        hmod_win_event_proc: Hinstance,
        pfn_win_event_proc: unsafe extern "system" fn(Hwineventhook, u32, Hwnd, i32, i32, u32, u32),
        id_process: u32,
        id_thread: u32,
        dw_flags: u32,
    ) -> Hwineventhook;
    fn UnhookWinEvent(h_win_event_hook: Hwineventhook) -> i32;
}

#[link(name = "gdi32")]
extern "system" {
    fn CreateRoundRectRgn(x1: i32, y1: i32, x2: i32, y2: i32, w: i32, h: i32) -> isize;
}

#[link(name = "dwmapi")]
extern "system" {
    fn DwmSetWindowAttribute(
        hwnd: Hwnd,
        dw_attribute: u32,
        pv_attribute: *const c_void,
        cb_attribute: u32,
    ) -> i32;
}

#[link(name = "kernel32")]
extern "system" {
    fn GetModuleHandleW(lp_module_name: *const u16) -> Hinstance;
    fn GetProcAddress(h_module: Hinstance, lp_proc_name: *const u8) -> *const c_void;
    fn GetLastError() -> u32;
}

unsafe fn set_window_accent(hwnd: Hwnd, state: u32, gradient_color: u32) {
    static FN_PTR: OnceLock<Option<SetWindowCompositionAttributeFn>> = OnceLock::new();
    let Some(func) = *FN_PTR.get_or_init(|| {
        let user32 = wide("user32.dll");
        let module = GetModuleHandleW(user32.as_ptr());
        if module == 0 {
            return None;
        }
        let proc = GetProcAddress(module, b"SetWindowCompositionAttribute\0".as_ptr());
        if proc.is_null() {
            return None;
        }
        Some(std::mem::transmute::<
            *const c_void,
            SetWindowCompositionAttributeFn,
        >(proc))
    }) else {
        return;
    };
    let mut policy = AccentPolicy {
        accent_state: state,
        accent_flags: 0,
        gradient_color,
        animation_id: 0,
    };
    let mut data = WindowCompositionAttribData {
        attrib: WCA_ACCENT_POLICY,
        pv_data: (&mut policy as *mut AccentPolicy).cast(),
        cb_data: std::mem::size_of::<AccentPolicy>(),
    };
    let _ = func(hwnd, &mut data);
}

unsafe fn set_dwm_u32(hwnd: Hwnd, attr: u32, value: u32) -> i32 {
    DwmSetWindowAttribute(
        hwnd,
        attr,
        (&value as *const u32).cast(),
        std::mem::size_of::<u32>() as u32,
    )
}

unsafe fn apply_backdrop(
    hwnd: Hwnd,
    backdrop: WidgetBackdrop,
    corner_radius: u8,
    is_dark: bool,
    show_shadow: bool,
) {
    // Always clear any custom GDI window region on ULW windows: SetWindowRgn does not
    // clip DWM's SetWindowCompositionAttribute blur and interferes with Win11 native corners.
    SetWindowRgn(hwnd, 0, 1);

    // Always reset system backdrop to NONE on UpdateLayeredWindow windows: toggling
    // DWMWA_SYSTEMBACKDROP_TYPE (Mica/MicaAlt) conflicts with ULW rounded corners in Win11.
    let _ = set_dwm_u32(hwnd, DWMWA_SYSTEMBACKDROP_TYPE, DWMSBT_NONE);

    let corner_pref: u32 = if !backdrop.is_enabled() {
        DWMWCP_DEFAULT
    } else if corner_radius == 0 {
        DWMWCP_DONOTROUND
    } else if corner_radius <= 5 {
        DWMWCP_ROUNDSMALL
    } else {
        DWMWCP_ROUND
    };
    let nc_policy: u32 = if backdrop.is_enabled() && !show_shadow && corner_radius == 0 {
        DWMNCRP_DISABLED
    } else {
        DWMNCRP_USEWINDOWSTYLE
    };
    let border_color: u32 = if backdrop.is_enabled() {
        DWMWA_COLOR_NONE
    } else {
        DWMWA_COLOR_DEFAULT
    };
    let _ = set_dwm_u32(hwnd, DWMWA_NCRENDERING_POLICY, nc_policy);
    let _ = set_dwm_u32(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, u32::from(is_dark));
    let _ = set_dwm_u32(hwnd, DWMWA_BORDER_COLOR, border_color);
    let _ = set_dwm_u32(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, corner_pref);

    match backdrop {
        WidgetBackdrop::None => {
            set_window_accent(hwnd, ACCENT_DISABLED, 0);
        }
        WidgetBackdrop::Blur | WidgetBackdrop::Mica | WidgetBackdrop::MicaAlt => {
            set_window_accent(hwnd, ACCENT_ENABLE_BLURBEHIND, 0);
        }
        WidgetBackdrop::Acrylic => {
            // Distinct translucent acrylic tint (AABBGGRR format).
            let tint = if is_dark {
                0x55_26_1E_18
            } else {
                0x45_FA_F7_F4
            };
            set_window_accent(hwnd, ACCENT_ENABLE_ACRYLICBLURBEHIND, tint);
        }
    }

    // Force DWM to rebuild the rounded composition frame after switching accent state.
    SetWindowPos(
        hwnd,
        0,
        0,
        0,
        0,
        0,
        SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
    );
}

#[link(name = "shell32")]
extern "system" {
    fn SHQueryUserNotificationState(pquns: *mut i32) -> i32;
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

// 0 = overlay, 1 = layered child, 2 = GDI child, 3 = fallback overlay
static TASKBAR_MODE_STATE: AtomicU8 = AtomicU8::new(0);
static TASKBAR_LAST_ERROR: OnceLock<Mutex<Option<String>>> = OnceLock::new();

fn set_taskbar_mode_state(mode: u8, err: Option<String>) {
    TASKBAR_MODE_STATE.store(mode, Ordering::Relaxed);
    if let Ok(mut guard) = TASKBAR_LAST_ERROR.get_or_init(|| Mutex::new(None)).lock() {
        *guard = err;
    }
}

pub(crate) fn taskbar_status(cfg: &WidgetsConfig) -> (&'static str, Option<String>) {
    if !cfg.taskbar.embed_in_taskbar && !cfg.taskbar.embed_gdi_child {
        return ("overlay", None);
    }
    let err = TASKBAR_LAST_ERROR
        .get()
        .and_then(|m| m.lock().ok())
        .and_then(|g| g.clone());
    let mode = match TASKBAR_MODE_STATE.load(Ordering::Relaxed) {
        1 => "layered",
        2 => "gdi",
        3 => "fallback",
        _ => "overlay",
    };
    (mode, err)
}

struct SharedControl {
    pending: Mutex<Option<(AppHandle, WidgetsConfig)>>,
    ctrl_hwnd: AtomicIsize,
    running: Mutex<bool>,
    shutdown_requested: AtomicBool,
    join_handle: Mutex<Option<thread::JoinHandle<()>>>,
    exited: (Mutex<bool>, Condvar),
}

static CONTROL: OnceLock<SharedControl> = OnceLock::new();
static TASKBAR_CREATED_MSG: OnceLock<u32> = OnceLock::new();
static CLASSES_REGISTERED: OnceLock<()> = OnceLock::new();

fn control() -> &'static SharedControl {
    CONTROL.get_or_init(|| SharedControl {
        pending: Mutex::new(None),
        ctrl_hwnd: AtomicIsize::new(0),
        running: Mutex::new(false),
        shutdown_requested: AtomicBool::new(false),
        join_handle: Mutex::new(None),
        exited: (Mutex::new(true), Condvar::new()),
    })
}

fn mark_widget_thread_exited() {
    let ctrl = control();
    if let Ok(mut running) = ctrl.running.lock() {
        *running = false;
    }
    let (lock, cvar) = &ctrl.exited;
    if let Ok(mut done) = lock.lock() {
        *done = true;
        cvar.notify_all();
    }
}

fn taskbar_created_msg() -> u32 {
    *TASKBAR_CREATED_MSG.get_or_init(|| unsafe {
        let name = wide("TaskbarCreated");
        RegisterWindowMessageW(name.as_ptr())
    })
}

struct Runtime {
    app: AppHandle,
    config: WidgetsConfig,
    snap: WidgetTelemetrySnapshot,
    ctrl_hwnd: Hwnd,
    taskbar_hwnd: Hwnd,
    floating_hwnd: Hwnd,
    last_revisions: Option<(u64, u64)>,
    last_day: String,
    tick_count: u64,
    pulse_phase: bool,
    tb_hovered: bool,
    fl_hovered: bool,
    tb_pos: Point,
    tb_size: (i32, i32),
    fl_pos: Point,
    fl_size: (i32, i32),
    dragging: bool,
    resizing: bool,
    drag_moved: bool,
    drag_start_cursor: Point,
    drag_start_win: Point,
    resize_start_width: i32,
    resize_start_scale: f32,
    zorder_burst_left: u8,
    tb_hidden_temp: bool,
    tb_embedded_parent: Hwnd,
    tb_embedded_gdi: bool,
    tb_embed_failed: bool,
    tb_gdi_rgn_key: (i32, i32, u8, u32),
    tb_lwa_alpha: u8,
    tb_blur_key: Option<(WidgetBackdrop, u8, bool, bool)>,
    fl_blur_key: Option<(WidgetBackdrop, u8, bool, bool)>,
    pending_data_refresh: bool,
    pending_theme_refresh: bool,
    store_cache: WidgetStoreCache,
}

thread_local! {
    static RUNTIME: RefCell<Option<Runtime>> = const { RefCell::new(None) };
}

/// Executes `f` against `RUNTIME` without ever panicking on re-entrant Win32 callbacks.
fn with_runtime<R>(f: impl FnOnce(&Runtime) -> R) -> Option<R> {
    RUNTIME.with(|slot| {
        let borrow = slot.try_borrow().ok()?;
        let rt = borrow.as_ref()?;
        Some(f(rt))
    })
}

/// Executes `f` mutably against `RUNTIME` without ever panicking on re-entrant Win32 callbacks.
fn with_runtime_mut<R>(f: impl FnOnce(&mut Runtime) -> R) -> Option<R> {
    RUNTIME.with(|slot| {
        let mut borrow = slot.try_borrow_mut().ok()?;
        let rt = borrow.as_mut()?;
        Some(f(rt))
    })
}

fn system_taskbar_is_dark() -> bool {
    use winreg::{enums::HKEY_CURRENT_USER, RegKey};
    let Ok(key) = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Themes\Personalize")
    else {
        return true;
    };
    key.get_value::<u32, _>("SystemUsesLightTheme")
        .map(|v| v == 0)
        .unwrap_or(true)
}

fn resolve_theme(app: &AppHandle, mode: WidgetThemeMode) -> bool {
    match mode {
        WidgetThemeMode::Dark => true,
        WidgetThemeMode::Light => false,
        WidgetThemeMode::SystemTaskbar => system_taskbar_is_dark(),
        WidgetThemeMode::FollowApp => settings::resolve_is_dark(app),
    }
}

unsafe fn window_scale(hwnd: Hwnd) -> f32 {
    let dpi = GetDpiForWindow(hwnd);
    if dpi >= 96 {
        dpi as f32 / 96.0
    } else {
        1.0
    }
}

unsafe fn enum_work_areas() -> Vec<PxRect> {
    unsafe extern "system" fn cb(
        hmon: Hmonitor,
        _hdc: isize,
        _rect: *mut Rect,
        data: Lparam,
    ) -> i32 {
        let out = &mut *(data as *mut Vec<PxRect>);
        let mut info = MonitorInfo {
            cb_size: std::mem::size_of::<MonitorInfo>() as u32,
            rc_monitor: Rect::default(),
            rc_work: Rect::default(),
            dw_flags: 0,
        };
        if GetMonitorInfoW(hmon, &mut info) != 0 {
            out.push(info.rc_work.into());
        }
        1
    }
    let mut areas: Vec<PxRect> = Vec::new();
    EnumDisplayMonitors(
        0,
        ptr::null(),
        cb,
        (&mut areas as *mut Vec<PxRect>) as Lparam,
    );
    areas
}

unsafe fn taskbar_bounds() -> Option<(PxRect, Option<PxRect>, PxRect)> {
    let cls = wide("Shell_TrayWnd");
    let tb_hwnd = FindWindowW(cls.as_ptr(), ptr::null());
    if tb_hwnd == 0 {
        return None;
    }
    let mut tb_rect = Rect::default();
    if GetWindowRect(tb_hwnd, &mut tb_rect) == 0 {
        return None;
    }
    let tray_cls = wide("TrayNotifyWnd");
    let tray_hwnd = FindWindowExW(tb_hwnd, 0, tray_cls.as_ptr(), ptr::null());
    let tray_rect = if tray_hwnd != 0 {
        let mut r = Rect::default();
        if GetWindowRect(tray_hwnd, &mut r) != 0 {
            Some(PxRect::from(r))
        } else {
            None
        }
    } else {
        None
    };

    let mon = MonitorFromWindow(tb_hwnd, MONITOR_DEFAULTTONEAREST);
    let mut mon_rect = PxRect {
        left: tb_rect.left,
        top: tb_rect.top,
        right: tb_rect.right,
        bottom: tb_rect.bottom,
    };
    if mon != 0 {
        let mut info = MonitorInfo {
            cb_size: std::mem::size_of::<MonitorInfo>() as u32,
            rc_monitor: Rect::default(),
            rc_work: Rect::default(),
            dw_flags: 0,
        };
        if GetMonitorInfoW(mon, &mut info) != 0 {
            mon_rect = info.rc_monitor.into();
        }
    }
    Some((tb_rect.into(), tray_rect, mon_rect))
}

unsafe fn is_fullscreen_active(self_tb: Hwnd, self_fl: Hwnd) -> bool {
    let mut state: i32 = 0;
    if SHQueryUserNotificationState(&mut state) == 0
        && matches!(state, QUNS_RUNNING_D3D_FULL_SCREEN | QUNS_PRESENTATION_MODE)
    {
        return true;
    }
    let fg = GetForegroundWindow();
    if fg == 0 || fg == self_tb || fg == self_fl {
        return false;
    }
    let mut cls_buf = [0u16; 64];
    let len = GetClassNameW(fg, cls_buf.as_mut_ptr(), cls_buf.len() as i32);
    if len > 0 {
        let cls = String::from_utf16_lossy(&cls_buf[..len as usize]);
        if matches!(
            cls.as_str(),
            "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
        ) {
            return false;
        }
    }
    let mut fg_rect = Rect::default();
    if GetWindowRect(fg, &mut fg_rect) == 0 {
        return false;
    }
    let mon = MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST);
    if mon == 0 {
        return false;
    }
    let mut info = MonitorInfo {
        cb_size: std::mem::size_of::<MonitorInfo>() as u32,
        rc_monitor: Rect::default(),
        rc_work: Rect::default(),
        dw_flags: 0,
    };
    if GetMonitorInfoW(mon, &mut info) == 0 {
        return false;
    }
    is_rect_fullscreen(fg_rect.into(), info.rc_monitor.into())
}

unsafe fn get_window_owner(hwnd: Hwnd) -> Hwnd {
    #[cfg(target_pointer_width = "64")]
    {
        GetWindowLongPtrW(hwnd, GWLP_HWNDPARENT)
    }
    #[cfg(not(target_pointer_width = "64"))]
    {
        GetWindowLongW(hwnd, GWLP_HWNDPARENT) as isize
    }
}

unsafe fn set_window_owner(hwnd: Hwnd, owner: Hwnd) {
    #[cfg(target_pointer_width = "64")]
    {
        SetWindowLongPtrW(hwnd, GWLP_HWNDPARENT, owner);
    }
    #[cfg(not(target_pointer_width = "64"))]
    {
        SetWindowLongW(hwnd, GWLP_HWNDPARENT, owner as i32);
    }
}

/// Find the desktop shell window that hosts `SHELLDLL_DefView` (either
/// `Progman` on Win11 24H2+ / default Win10, or a top-level `WorkerW`).
/// Owning the floating popup to this window keeps it visible during `Win+D`.
unsafe fn find_desktop_host_hwnd() -> Hwnd {
    let progman_cls = wide("Progman");
    let defview_cls = wide("SHELLDLL_DefView");
    let worker_cls = wide("WorkerW");
    let progman = FindWindowW(progman_cls.as_ptr(), ptr::null());
    if progman != 0 && FindWindowExW(progman, 0, defview_cls.as_ptr(), ptr::null()) != 0 {
        return progman;
    }
    let mut prev = 0;
    for _ in 0..128 {
        let worker = FindWindowExW(0, prev, worker_cls.as_ptr(), ptr::null());
        if worker == 0 {
            break;
        }
        if FindWindowExW(worker, 0, defview_cls.as_ptr(), ptr::null()) != 0 {
            return worker;
        }
        prev = worker;
    }
    progman
}

fn floating_z_order(cfg: &FloatingWidgetConfig) -> Hwnd {
    if cfg.always_on_top {
        HWND_TOPMOST
    } else if cfg.pin_to_desktop {
        HWND_BOTTOM
    } else {
        HWND_NOTOPMOST
    }
}

impl Runtime {
    unsafe fn apply_window_styles(&mut self) {
        if self.floating_hwnd != 0 {
            let mut ex = GetWindowLongW(self.floating_hwnd, GWL_EXSTYLE) as u32;
            if self.config.floating.click_through {
                ex |= WS_EX_TRANSPARENT;
            } else {
                ex &= !WS_EX_TRANSPARENT;
            }
            SetWindowLongW(self.floating_hwnd, GWL_EXSTYLE, ex as i32);
            let desired_owner =
                if self.config.floating.pin_to_desktop && !self.config.floating.always_on_top {
                    find_desktop_host_hwnd()
                } else {
                    0
                };
            if get_window_owner(self.floating_hwnd) != desired_owner {
                set_window_owner(self.floating_hwnd, desired_owner);
            }
            let z = floating_z_order(&self.config.floating);
            SetWindowPos(
                self.floating_hwnd,
                z,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
        }
    }

    unsafe fn refresh_data(&mut self, force_full: bool) {
        let day = chrono::Local::now().date_naive().to_string();
        let revs = read_db_revisions(&self.app, &mut self.store_cache);
        let full_changed = force_full
            || self.last_day != day
            || revs.map(|r| r.0) != self.last_revisions.map(|r| r.0);
        let obs_changed = revs.map(|r| r.1) != self.last_revisions.map(|r| r.1);

        if full_changed {
            self.snap = refresh_full(&self.app, &self.config, &self.snap, &mut self.store_cache);
            self.last_day = day;
            self.last_revisions = revs;
        } else if obs_changed {
            self.snap = refresh_quotas_only(&self.app, &self.snap, &mut self.store_cache);
            self.last_revisions = revs;
        }
        if self.config.needs_activity() {
            refresh_activity_only(&mut self.snap, self.config.include_ttft);
        } else {
            self.snap.active_sessions = 0;
            self.snap.featured_speed = None;
        }
    }

    unsafe fn sync_taskbar_geometry_and_render(&mut self, force_render: bool) {
        if !self.config.taskbar.enabled || self.taskbar_hwnd == 0 {
            if self.taskbar_hwnd != 0 {
                ShowWindow(self.taskbar_hwnd, SW_HIDE);
            }
            return;
        }

        let Some((tb_rect, tray_rect, mon_rect)) = taskbar_bounds() else {
            self.tb_hidden_temp = true;
            ShowWindow(self.taskbar_hwnd, SW_HIDE);
            return;
        };
        let should_hide = is_taskbar_collapsed(tb_rect, mon_rect)
            || (self.config.taskbar.auto_hide_fullscreen
                && is_fullscreen_active(self.taskbar_hwnd, self.floating_hwnd));
        if should_hide {
            self.tb_hidden_temp = true;
            ShowWindow(self.taskbar_hwnd, SW_HIDE);
            return;
        }

        let scale = window_scale(self.taskbar_hwnd);
        let is_dark = resolve_theme(&self.app, self.config.taskbar.theme);
        let tb_h = tb_rect.height().min(tb_rect.width());
        let (w, h) = measure_taskbar_size(&self.config.taskbar, &self.snap, tb_h, scale, is_dark);
        let offset_px = (self.config.taskbar.offset_x as f32 * scale).round() as i32;
        let offset_y_px = (self.config.taskbar.offset_y as f32 * scale).round() as i32;
        let Some(mut origin) = compute_taskbar_origin(
            tb_rect,
            tray_rect,
            PxSize {
                width: w,
                height: h,
            },
            self.config.taskbar.anchor,
            offset_px,
            scale,
        ) else {
            ShowWindow(self.taskbar_hwnd, SW_HIDE);
            return;
        };
        origin.y += offset_y_px;

        let moved_or_resized =
            origin.x != self.tb_pos.x || origin.y != self.tb_pos.y || (w, h) != self.tb_size;
        self.tb_pos = Point {
            x: origin.x,
            y: origin.y,
        };
        self.tb_size = (w, h);

        let embedded_parent = self.tb_embedded_parent;
        let embedded_gdi = self.tb_embedded_gdi;
        if force_render || moved_or_resized || self.tb_hidden_temp {
            let mut target_pos = self.tb_pos;
            if embedded_parent != 0 {
                ScreenToClient(embedded_parent, &mut target_pos);
            }
            if embedded_parent != 0 && embedded_gdi {
                let alpha = (self.config.taskbar.opacity.clamp(0.1, 1.0) * 255.0).round() as u8;
                if alpha != self.tb_lwa_alpha || force_render || self.tb_hidden_temp {
                    // Win11 XAML taskbar (DesktopWindowContentBridge) composites non-layered
                    // GDI children and ULW children underneath its Acrylic surface; LWA_ALPHA
                    // keeps the child window in a DWM layer above the bridge.
                    if SetLayeredWindowAttributes(self.taskbar_hwnd, 0, alpha, LWA_ALPHA) == 0 {
                        let err = GetLastError();
                        eprintln!(
                            "TokenScope taskbar SetLayeredWindowAttributes failed: err={err}"
                        );
                        self.tb_embed_failed = true;
                        set_taskbar_mode_state(
                            3,
                            Some(format!("SetLayeredWindowAttributes err={err}")),
                        );
                        PostMessageW(self.ctrl_hwnd, WM_APP_RECONCILE_EMBED, 0, 0);
                        return;
                    }
                    self.tb_lwa_alpha = alpha;
                }
                let rgn_key = (w, h, self.config.taskbar.corner_radius, scale.to_bits());
                if rgn_key != self.tb_gdi_rgn_key {
                    let r2 = (((self.config.taskbar.corner_radius as f32 * scale)
                        .min(h as f32 * 0.49))
                        * 2.0)
                        .round() as i32;
                    let rgn = CreateRoundRectRgn(0, 0, w + 1, h + 1, r2, r2);
                    // Defer repaint until after RUNTIME borrow_mut() ends.
                    SetWindowRgn(self.taskbar_hwnd, rgn, 0);
                    self.tb_gdi_rgn_key = rgn_key;
                }
                SetWindowPos(
                    self.taskbar_hwnd,
                    HWND_TOP,
                    target_pos.x,
                    target_pos.y,
                    w,
                    h,
                    SWP_NOACTIVATE,
                );
                ShowWindow(self.taskbar_hwnd, SW_SHOWNA);
                // Do not call UpdateWindow here: synchronous WM_PAINT would re-enter
                // taskbar_wnd_proc while RUNTIME is mutably borrowed, causing try_borrow()
                // to skip render_taskbar_gdi and validate an empty frame via DefWindowProcW.
                InvalidateRect(self.taskbar_hwnd, ptr::null(), 0);
                self.tb_hidden_temp = false;
                return;
            }
            let presented = render_taskbar(
                self.taskbar_hwnd,
                RenderFrame {
                    pos: target_pos,
                    width: w,
                    height: h,
                    scale,
                    dpi_scale: scale,
                    is_dark,
                    hovered: self.tb_hovered,
                    pulse_phase: self.pulse_phase,
                },
                &self.config.taskbar,
                &self.snap,
            );
            let tb_backdrop = if embedded_parent == 0 {
                self.config.taskbar.backdrop
            } else {
                WidgetBackdrop::None
            };
            let tb_key = (
                tb_backdrop,
                self.config.taskbar.corner_radius,
                is_dark,
                false,
            );
            if self.tb_blur_key != Some(tb_key) {
                apply_backdrop(
                    self.taskbar_hwnd,
                    tb_backdrop,
                    self.config.taskbar.corner_radius,
                    is_dark,
                    false,
                );
                self.tb_blur_key = Some(tb_key);
            }
            if embedded_parent != 0 && !presented {
                // Cross-process layered child rendering rejected by this Windows build:
                // gracefully fall back to safe overlay mode.
                let err = GetLastError();
                eprintln!("TokenScope taskbar layered child UpdateLayeredWindow failed: err={err}");
                self.tb_embed_failed = true;
                set_taskbar_mode_state(3, Some(format!("UpdateLayeredWindow err={err}")));
                PostMessageW(self.ctrl_hwnd, WM_APP_RECONCILE_EMBED, 0, 0);
                return;
            }
            let z_after = if embedded_parent != 0 {
                HWND_TOP
            } else {
                HWND_TOPMOST
            };
            SetWindowPos(
                self.taskbar_hwnd,
                z_after,
                target_pos.x,
                target_pos.y,
                w,
                h,
                SWP_NOACTIVATE,
            );
            ShowWindow(self.taskbar_hwnd, SW_SHOWNA);
            self.tb_hidden_temp = false;
        } else if embedded_parent == 0 && !is_taskbar_strip_above_shell_tray(self.taskbar_hwnd) {
            // Keep strip above Shell_TrayWnd after Windows 11 taskbar clicks or Win+D.
            SetWindowPos(
                self.taskbar_hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }

    unsafe fn sync_floating_geometry_and_render(&mut self, force_render: bool) {
        if !self.config.floating.enabled || self.floating_hwnd == 0 {
            if self.floating_hwnd != 0 {
                ShowWindow(self.floating_hwnd, SW_HIDE);
            }
            return;
        }
        if self.config.floating.auto_hide_fullscreen
            && is_fullscreen_active(self.taskbar_hwnd, self.floating_hwnd)
        {
            ShowWindow(self.floating_hwnd, SW_HIDE);
            return;
        }
        let dpi_scale = window_scale(self.floating_hwnd);
        let scale = dpi_scale * self.config.floating.scale.clamp(0.75, 1.6);
        let is_dark = resolve_theme(&self.app, self.config.floating.theme);
        let (w, h) = measure_floating_size(&self.config.floating, &self.snap, scale, is_dark);
        let work_areas = enum_work_areas();
        let raw_pos = match (self.config.floating.x, self.config.floating.y) {
            (Some(x), Some(y)) => PxPoint { x, y },
            _ => {
                let primary = work_areas.first().copied().unwrap_or(PxRect {
                    left: 0,
                    top: 0,
                    right: 1920,
                    bottom: 1080,
                });
                default_floating_origin(
                    primary,
                    PxSize {
                        width: w,
                        height: h,
                    },
                    scale,
                )
            }
        };
        let snap_px = if self.config.floating.snap_to_edges {
            12
        } else {
            0
        };
        let clamped = snap_and_clamp_floating(
            raw_pos,
            PxSize {
                width: w,
                height: h,
            },
            &work_areas,
            snap_px,
        );
        let size_changed = (w, h) != self.fl_size;
        let pos_changed = clamped.x != self.fl_pos.x || clamped.y != self.fl_pos.y;
        self.fl_pos = Point {
            x: clamped.x,
            y: clamped.y,
        };
        self.fl_size = (w, h);

        if force_render || size_changed || pos_changed {
            render_floating(
                self.floating_hwnd,
                RenderFrame {
                    pos: self.fl_pos,
                    width: w,
                    height: h,
                    scale,
                    dpi_scale,
                    is_dark,
                    hovered: self.fl_hovered,
                    pulse_phase: self.pulse_phase,
                },
                &self.config.floating,
                &self.snap,
            );
            let fl_backdrop = self.config.floating.backdrop;
            let fl_key = (
                fl_backdrop,
                self.config.floating.corner_radius,
                is_dark,
                self.config.floating.show_shadow,
            );
            if self.fl_blur_key != Some(fl_key) {
                apply_backdrop(
                    self.floating_hwnd,
                    fl_backdrop,
                    self.config.floating.corner_radius,
                    is_dark,
                    self.config.floating.show_shadow,
                );
                self.fl_blur_key = Some(fl_key);
            }
            if !self.resizing {
                let z = floating_z_order(&self.config.floating);
                SetWindowPos(
                    self.floating_hwnd,
                    z,
                    self.fl_pos.x,
                    self.fl_pos.y,
                    w,
                    h,
                    SWP_NOACTIVATE,
                );
                ShowWindow(self.floating_hwnd, SW_SHOWNA);
            }
        }
    }

    unsafe fn flush_pending_refresh(&mut self) {
        if self.dragging || self.resizing {
            return;
        }
        let data = self.pending_data_refresh;
        let theme = self.pending_theme_refresh;
        self.pending_data_refresh = false;
        self.pending_theme_refresh = false;
        if data {
            self.refresh_data(true);
            self.render_all(true);
        } else if theme {
            self.render_all(true);
        }
    }

    unsafe fn render_all(&mut self, force: bool) {
        self.apply_window_styles();
        self.sync_taskbar_geometry_and_render(force);
        self.sync_floating_geometry_and_render(force);
    }

    unsafe fn handle_menu_command(&mut self, cmd: usize) {
        match cmd {
            MENU_REFRESH => {
                crate::tray::refresh_now(&self.app);
                self.refresh_data(true);
                self.render_all(true);
            }
            MENU_TOGGLE_FLOATING => {
                let next = !self.config.floating.enabled;
                if let Ok(cfg) = update_config_in_place(&self.app, |c| c.floating.enabled = next) {
                    self.config = cfg;
                }
            }
            MENU_TOGGLE_TASKBAR => {
                let next = !self.config.taskbar.enabled;
                if let Ok(cfg) = update_config_in_place(&self.app, |c| c.taskbar.enabled = next) {
                    self.config = cfg;
                }
            }
            MENU_LAYOUT_COMPACT => {
                if let Ok(cfg) = update_config_in_place(&self.app, |c| {
                    c.floating.layout = FloatingLayout::Compact;
                }) {
                    self.config = cfg;
                }
            }
            MENU_LAYOUT_STANDARD => {
                if let Ok(cfg) = update_config_in_place(&self.app, |c| {
                    c.floating.layout = FloatingLayout::Standard;
                }) {
                    self.config = cfg;
                }
            }
            MENU_LAYOUT_MINIMAL => {
                if let Ok(cfg) = update_config_in_place(&self.app, |c| {
                    c.floating.layout = FloatingLayout::Minimal;
                }) {
                    self.config = cfg;
                }
            }
            MENU_TOGGLE_TOPMOST => {
                let next = !self.config.floating.always_on_top;
                if let Ok(cfg) = update_config_in_place(&self.app, |c| {
                    c.floating.always_on_top = next;
                    if next {
                        c.floating.pin_to_desktop = false;
                    }
                }) {
                    self.config = cfg;
                }
            }
            MENU_TOGGLE_PIN_DESKTOP => {
                let next = !self.config.floating.pin_to_desktop;
                if let Ok(cfg) = update_config_in_place(&self.app, |c| {
                    c.floating.pin_to_desktop = next;
                    if next {
                        c.floating.always_on_top = false;
                    }
                }) {
                    self.config = cfg;
                }
            }
            MENU_TOGGLE_LOCK => {
                let next = !self.config.floating.locked;
                if let Ok(cfg) = update_config_in_place(&self.app, |c| c.floating.locked = next) {
                    self.config = cfg;
                }
            }
            MENU_TOGGLE_CLICK_THROUGH => {
                let next = !self.config.floating.click_through;
                if let Ok(cfg) =
                    update_config_in_place(&self.app, |c| c.floating.click_through = next)
                {
                    self.config = cfg;
                }
            }
            _ => {}
        }
    }
}

unsafe fn show_taskbar_menu_detached(hwnd: Hwnd) {
    let Some(cfg) = with_runtime(|rt| rt.config.clone()) else {
        return;
    };
    let menu = CreatePopupMenu();
    if menu == 0 {
        return;
    }
    append(menu, MF_STRING, MENU_OPEN_MAIN, "打开 TokenScope");
    append(menu, MF_STRING, MENU_REFRESH, "立即刷新数据");
    AppendMenuW(menu, MF_SEPARATOR, 0, ptr::null());
    append(
        menu,
        if cfg.floating.enabled {
            MF_STRING | MF_CHECKED
        } else {
            MF_STRING
        },
        MENU_TOGGLE_FLOATING,
        "桌面悬浮面板",
    );
    AppendMenuW(menu, MF_SEPARATOR, 0, ptr::null());
    append(menu, MF_STRING, MENU_HIDE_SELF, "隐藏任务栏监控条");
    let cmd = popup(hwnd, menu);
    DestroyMenu(menu);
    if cmd == MENU_OPEN_MAIN {
        if let Some(app) = with_runtime(|rt| rt.app.clone()) {
            let _ = show_or_create_main_window(&app);
        }
    } else if cmd == MENU_HIDE_SELF {
        if let Some(app) = with_runtime(|rt| rt.app.clone()) {
            let _ = update_config_in_place(&app, |c| c.taskbar.enabled = false);
        }
    } else if cmd != 0 {
        with_runtime_mut(|rt| rt.handle_menu_command(cmd));
    }
}

unsafe fn show_floating_menu_detached(hwnd: Hwnd) {
    let Some(cfg) = with_runtime(|rt| rt.config.clone()) else {
        return;
    };
    let menu = CreatePopupMenu();
    if menu == 0 {
        return;
    }
    append(menu, MF_STRING, MENU_OPEN_MAIN, "打开 TokenScope");
    append(menu, MF_STRING, MENU_REFRESH, "立即刷新数据");
    AppendMenuW(menu, MF_SEPARATOR, 0, ptr::null());
    append(
        menu,
        if cfg.floating.layout == FloatingLayout::Compact {
            MF_STRING | MF_CHECKED
        } else {
            MF_STRING
        },
        MENU_LAYOUT_COMPACT,
        "布局：紧凑胶囊",
    );
    append(
        menu,
        if cfg.floating.layout == FloatingLayout::Standard {
            MF_STRING | MF_CHECKED
        } else {
            MF_STRING
        },
        MENU_LAYOUT_STANDARD,
        "布局：标准卡片",
    );
    append(
        menu,
        if cfg.floating.layout == FloatingLayout::Minimal {
            MF_STRING | MF_CHECKED
        } else {
            MF_STRING
        },
        MENU_LAYOUT_MINIMAL,
        "布局：极简透明",
    );
    AppendMenuW(menu, MF_SEPARATOR, 0, ptr::null());
    append(
        menu,
        if cfg.floating.always_on_top {
            MF_STRING | MF_CHECKED
        } else {
            MF_STRING
        },
        MENU_TOGGLE_TOPMOST,
        "始终置顶",
    );
    append(
        menu,
        if cfg.floating.pin_to_desktop {
            MF_STRING | MF_CHECKED
        } else {
            MF_STRING
        },
        MENU_TOGGLE_PIN_DESKTOP,
        "固定在桌面（Win+D 不隐藏）",
    );
    append(
        menu,
        if cfg.floating.locked {
            MF_STRING | MF_CHECKED
        } else {
            MF_STRING
        },
        MENU_TOGGLE_LOCK,
        "锁定位置",
    );
    append(
        menu,
        if cfg.floating.click_through {
            MF_STRING | MF_CHECKED
        } else {
            MF_STRING
        },
        MENU_TOGGLE_CLICK_THROUGH,
        "鼠标穿透",
    );
    append(
        menu,
        if cfg.taskbar.enabled {
            MF_STRING | MF_CHECKED
        } else {
            MF_STRING
        },
        MENU_TOGGLE_TASKBAR,
        "任务栏监控条",
    );
    AppendMenuW(menu, MF_SEPARATOR, 0, ptr::null());
    append(menu, MF_STRING, MENU_HIDE_SELF, "隐藏悬浮面板");
    let cmd = popup(hwnd, menu);
    DestroyMenu(menu);
    if cmd == MENU_OPEN_MAIN {
        if let Some(app) = with_runtime(|rt| rt.app.clone()) {
            let _ = show_or_create_main_window(&app);
        }
    } else if cmd == MENU_HIDE_SELF {
        if let Some(app) = with_runtime(|rt| rt.app.clone()) {
            let _ = update_config_in_place(&app, |c| c.floating.enabled = false);
        }
    } else if cmd != 0 {
        with_runtime_mut(|rt| rt.handle_menu_command(cmd));
    }
    with_runtime_mut(|rt| {
        if rt.config.floating.enabled
            && rt.config.floating.pin_to_desktop
            && !rt.config.floating.always_on_top
        {
            rt.apply_window_styles();
        }
    });
}

unsafe fn append(menu: Hmenu, flags: u32, id: usize, label: &str) {
    let w = wide(label);
    AppendMenuW(menu, flags, id, w.as_ptr());
}

unsafe fn popup(hwnd: Hwnd, menu: Hmenu) -> usize {
    let mut pt = Point { x: 0, y: 0 };
    GetCursorPos(&mut pt);
    SetForegroundWindow(hwnd);
    let cmd = TrackPopupMenu(
        menu,
        TPM_RIGHTBUTTON | TPM_RETURNCMD | TPM_NONOTIFY,
        pt.x,
        pt.y,
        0,
        hwnd,
        ptr::null(),
    ) as usize;
    PostMessageW(hwnd, WM_NULL, 0, 0);
    cmd
}

unsafe fn request_mouse_leave(hwnd: Hwnd) {
    let mut tme = TrackMouseEvent {
        cb_size: std::mem::size_of::<TrackMouseEvent>() as u32,
        dw_flags: TME_LEAVE,
        hwnd_track: hwnd,
        dw_hover_time: 0,
    };
    TrackMouseEvent(&mut tme);
}

unsafe fn shell_tray_has_xaml_bridge(shell_tray: Hwnd) -> bool {
    let cls = wide("Windows.UI.Composition.DesktopWindowContentBridge");
    FindWindowExW(shell_tray, 0, cls.as_ptr(), ptr::null()) != 0
}

unsafe fn create_taskbar_window(shell_tray: Hwnd, _use_gdi: bool) -> Result<Hwnd, u32> {
    let h_instance = GetModuleHandleW(ptr::null());
    let tb_cls = wide("TokenScopeTaskbarWidget");
    let tb_title = wide("TokenScope Taskbar");
    let (style, ex_style, parent) = if shell_tray != 0 {
        // Always include WS_EX_LAYERED on embedded WS_CHILD windows so LWA_ALPHA
        // promotes them above Win11's DesktopWindowContentBridge.
        (
            WS_CHILD | WS_CLIPSIBLINGS,
            WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            shell_tray,
        )
    } else {
        (
            WS_POPUP,
            WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
            0,
        )
    };
    let hwnd = CreateWindowExW(
        ex_style,
        tb_cls.as_ptr(),
        tb_title.as_ptr(),
        style,
        0,
        0,
        100,
        32,
        parent,
        0,
        h_instance,
        ptr::null_mut(),
    );
    if hwnd == 0 {
        Err(GetLastError())
    } else {
        Ok(hwnd)
    }
}

unsafe fn recreate_taskbar_hwnd(
    old_hwnd: Hwnd,
    shell_tray: Hwnd,
    use_gdi: bool,
) -> Result<Hwnd, u32> {
    if old_hwnd != 0 {
        SetWindowRgn(old_hwnd, 0, 0);
        if GetParent(old_hwnd) != 0 {
            SetParent(old_hwnd, 0);
        }
        DestroyWindow(old_hwnd);
    }
    create_taskbar_window(shell_tray, use_gdi)
}

unsafe fn detach_taskbar_child(tb_widget: Hwnd) {
    if tb_widget == 0 {
        return;
    }
    SetWindowRgn(tb_widget, 0, 1);
    SetParent(tb_widget, 0);
}

unsafe fn reconcile_taskbar_embed_detached() {
    let info = with_runtime(|rt| {
        let want_embed = rt.config.taskbar.enabled
            && (rt.config.taskbar.embed_in_taskbar || rt.config.taskbar.embed_gdi_child)
            && !rt.tb_embed_failed;
        (
            rt.taskbar_hwnd,
            want_embed,
            rt.config.taskbar.embed_gdi_child,
            rt.tb_embedded_parent,
            rt.tb_embedded_gdi,
            rt.tb_embed_failed,
        )
    });
    let Some((tb_widget, want_embed, want_gdi, current_parent, current_gdi, embed_failed)) = info
    else {
        return;
    };

    if want_embed {
        let cls = wide("Shell_TrayWnd");
        let shell_tray = FindWindowW(cls.as_ptr(), ptr::null());
        if shell_tray == 0 {
            if current_parent != 0 {
                if let Ok(new_hwnd) = recreate_taskbar_hwnd(tb_widget, 0, false) {
                    with_runtime_mut(|rt| {
                        rt.taskbar_hwnd = new_hwnd;
                        rt.tb_embedded_parent = 0;
                        rt.tb_embedded_gdi = false;
                        rt.tb_gdi_rgn_key = (0, 0, 0, 0);
                        rt.tb_lwa_alpha = 0;
                        rt.tb_hidden_temp = true;
                    });
                }
            }
            set_taskbar_mode_state(0, Some("Shell_TrayWnd not found".into()));
            return;
        }
        // On Win11 XAML taskbars (DesktopWindowContentBridge), attaching a cross-process
        // WS_CHILD to Shell_TrayWnd causes Explorer.EXE crashes in Windows.UI.Xaml.dll
        // (0xc000027b). Refuse cross-process embedding and stay in safe overlay mode.
        if shell_tray_has_xaml_bridge(shell_tray) {
            if current_parent != 0 {
                if let Ok(overlay_hwnd) = recreate_taskbar_hwnd(tb_widget, 0, false) {
                    with_runtime_mut(|rt| {
                        rt.taskbar_hwnd = overlay_hwnd;
                        rt.tb_embedded_parent = 0;
                        rt.tb_embedded_gdi = false;
                        rt.tb_gdi_rgn_key = (0, 0, 0, 0);
                        rt.tb_lwa_alpha = 0;
                        rt.tb_embed_failed = true;
                        rt.tb_hidden_temp = true;
                    });
                }
            } else {
                with_runtime_mut(|rt| rt.tb_embed_failed = true);
            }
            set_taskbar_mode_state(
                3,
                Some(
                    "Win11 XAML 任务栏不支持跨进程嵌入，已自动使用安全悬浮避免资源管理器崩溃"
                        .into(),
                ),
            );
            return;
        }
        let effective_gdi = want_gdi;
        if current_parent != shell_tray
            || current_gdi != effective_gdi
            || tb_widget == 0
            || GetParent(tb_widget) != shell_tray
        {
            // Recreate directly as a WS_CHILD of Shell_TrayWnd to avoid WS_POPUP->WS_CHILD
            // mutation quirks and WM_WINDOWPOSCHANGING HWND_TOPMOST conflicts during SetParent.
            match recreate_taskbar_hwnd(tb_widget, shell_tray, effective_gdi) {
                Ok(child_hwnd) if GetParent(child_hwnd) == shell_tray => {
                    with_runtime_mut(|rt| {
                        rt.taskbar_hwnd = child_hwnd;
                        rt.tb_embedded_parent = shell_tray;
                        rt.tb_embedded_gdi = effective_gdi;
                        rt.tb_gdi_rgn_key = (0, 0, 0, 0);
                        rt.tb_lwa_alpha = 0;
                        rt.tb_hidden_temp = true;
                    });
                    set_taskbar_mode_state(if want_gdi { 2 } else { 1 }, None);
                }
                Ok(bad_hwnd) => {
                    let msg = format!(
                        "GetParent mismatch ({} != {shell_tray})",
                        GetParent(bad_hwnd)
                    );
                    eprintln!("TokenScope taskbar embed failed: {msg}");
                    let fallback_hwnd = recreate_taskbar_hwnd(bad_hwnd, 0, false).unwrap_or(0);
                    with_runtime_mut(|rt| {
                        rt.taskbar_hwnd = fallback_hwnd;
                        rt.tb_embedded_parent = 0;
                        rt.tb_embedded_gdi = false;
                        rt.tb_gdi_rgn_key = (0, 0, 0, 0);
                        rt.tb_lwa_alpha = 0;
                        rt.tb_embed_failed = true;
                        rt.tb_hidden_temp = true;
                    });
                    set_taskbar_mode_state(3, Some(msg));
                }
                Err(err) => {
                    let msg = format!("CreateWindowExW err={err}");
                    eprintln!("TokenScope taskbar embed failed: {msg}");
                    let fallback_hwnd = create_taskbar_window(0, false).unwrap_or(0);
                    with_runtime_mut(|rt| {
                        rt.taskbar_hwnd = fallback_hwnd;
                        rt.tb_embedded_parent = 0;
                        rt.tb_embedded_gdi = false;
                        rt.tb_gdi_rgn_key = (0, 0, 0, 0);
                        rt.tb_lwa_alpha = 0;
                        rt.tb_embed_failed = true;
                        rt.tb_hidden_temp = true;
                    });
                    set_taskbar_mode_state(3, Some(msg));
                }
            }
        } else {
            set_taskbar_mode_state(if want_gdi { 2 } else { 1 }, None);
        }
    } else {
        if current_parent != 0 {
            if let Ok(overlay_hwnd) = recreate_taskbar_hwnd(tb_widget, 0, false) {
                with_runtime_mut(|rt| {
                    rt.taskbar_hwnd = overlay_hwnd;
                    rt.tb_embedded_parent = 0;
                    rt.tb_embedded_gdi = false;
                    rt.tb_gdi_rgn_key = (0, 0, 0, 0);
                    rt.tb_lwa_alpha = 0;
                    rt.tb_hidden_temp = true;
                });
            }
        }
        let err = if embed_failed {
            TASKBAR_LAST_ERROR
                .get()
                .and_then(|m| m.lock().ok())
                .and_then(|g| g.clone())
        } else {
            None
        };
        set_taskbar_mode_state(if embed_failed { 3 } else { 0 }, err);
    }
}

unsafe fn is_taskbar_strip_above_shell_tray(tb_widget: Hwnd) -> bool {
    let cls = wide("Shell_TrayWnd");
    let shell_tray = FindWindowW(cls.as_ptr(), ptr::null());
    if shell_tray == 0 || tb_widget == 0 {
        return true;
    }
    let mut cur = GetWindow(shell_tray, GW_HWNDPREV);
    for _ in 0..64 {
        if cur == 0 {
            return false;
        }
        if cur == tb_widget {
            return true;
        }
        cur = GetWindow(cur, GW_HWNDPREV);
    }
    false
}

unsafe fn raise_taskbar_if_needed(ctrl_hwnd: Hwnd, arm_burst: bool) {
    let raise_target = with_runtime_mut(|rt| {
        if rt.tb_embedded_parent != 0 {
            return None;
        }
        if arm_burst {
            rt.zorder_burst_left = 8;
        }
        if rt.config.taskbar.enabled && !rt.tb_hidden_temp && rt.taskbar_hwnd != 0 {
            Some((
                rt.taskbar_hwnd,
                rt.floating_hwnd,
                rt.config.taskbar.auto_hide_fullscreen,
            ))
        } else {
            None
        }
    })
    .flatten();
    if let Some((tb_hwnd, fl_hwnd, auto_hide_fs)) = raise_target {
        if auto_hide_fs && is_fullscreen_active(tb_hwnd, fl_hwnd) {
            with_runtime_mut(|rt| rt.tb_hidden_temp = true);
            ShowWindow(tb_hwnd, SW_HIDE);
            KillTimer(ctrl_hwnd, TIMER_ZORDER_ID);
            return;
        }
        if !is_taskbar_strip_above_shell_tray(tb_hwnd) {
            SetWindowPos(
                tb_hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
            ShowWindow(tb_hwnd, SW_SHOWNA);
        }
    }
    if arm_burst {
        SetTimer(ctrl_hwnd, TIMER_ZORDER_ID, TIMER_ZORDER_MS, 0);
    }
}

unsafe extern "system" fn foreground_event_proc(
    _hook: Hwineventhook,
    _event: u32,
    _hwnd: Hwnd,
    _id_object: i32,
    _id_child: i32,
    _event_thread: u32,
    _event_time: u32,
) {
    // Runs out-of-context on the widget thread; keep it strictly non-blocking
    // and never touch RUNTIME directly inside the hook callback.
    let ctrl_hwnd = control().ctrl_hwnd.load(Ordering::SeqCst);
    if ctrl_hwnd != 0 {
        PostMessageW(ctrl_hwnd, WM_APP_RAISE_TASKBAR, 0, 0);
    }
}

unsafe extern "system" fn ctrl_wnd_proc(
    hwnd: Hwnd,
    msg: u32,
    w_param: Wparam,
    l_param: Lparam,
) -> Lresult {
    if msg == taskbar_created_msg() {
        with_runtime_mut(|rt| {
            rt.tb_embedded_parent = 0;
            rt.tb_embed_failed = false;
            rt.tb_hidden_temp = true;
        });
        reconcile_taskbar_embed_detached();
        with_runtime_mut(|rt| {
            rt.sync_taskbar_geometry_and_render(true);
            if rt.config.floating.pin_to_desktop {
                rt.apply_window_styles();
                rt.sync_floating_geometry_and_render(true);
            }
        });
        return 0;
    }

    match msg {
        WM_APP_APPLY => {
            let pending = control().pending.lock().ok().and_then(|mut p| p.take());
            if let Some((app, cfg)) = pending {
                if !cfg.any_enabled() {
                    shutdown_inside_thread();
                    return 0;
                }
                with_runtime_mut(|rt| {
                    rt.app = app;
                    let needs_refresh = rt.config.currency != cfg.currency
                        || rt.config.needs_daily_trend() != cfg.needs_daily_trend();
                    if rt.config.taskbar.embed_in_taskbar != cfg.taskbar.embed_in_taskbar
                        || rt.config.taskbar.embed_gdi_child != cfg.taskbar.embed_gdi_child
                    {
                        rt.tb_embed_failed = false;
                    }
                    rt.config = cfg;
                    if needs_refresh {
                        rt.refresh_data(true);
                    } else if rt.config.needs_activity() {
                        refresh_activity_only(&mut rt.snap, rt.config.include_ttft);
                    }
                });
                reconcile_taskbar_embed_detached();
                with_runtime_mut(|rt| rt.render_all(true));
            }
            0
        }
        WM_APP_THEME => {
            with_runtime_mut(|rt| {
                if rt.dragging || rt.resizing {
                    rt.pending_theme_refresh = true;
                } else {
                    rt.render_all(true);
                }
            });
            0
        }
        WM_APP_DATA => {
            with_runtime_mut(|rt| {
                if rt.dragging || rt.resizing {
                    rt.pending_data_refresh = true;
                } else {
                    rt.refresh_data(true);
                    rt.render_all(true);
                }
            });
            0
        }
        WM_APP_RECONCILE_EMBED => {
            reconcile_taskbar_embed_detached();
            with_runtime_mut(|rt| rt.sync_taskbar_geometry_and_render(true));
            0
        }
        WM_APP_SHUTDOWN => {
            shutdown_inside_thread();
            0
        }
        WM_APP_RAISE_TASKBAR => {
            raise_taskbar_if_needed(hwnd, true);
            0
        }
        WM_TIMER if w_param == TIMER_ZORDER_ID => {
            raise_taskbar_if_needed(hwnd, false);
            let done = with_runtime_mut(|rt| {
                rt.zorder_burst_left = rt.zorder_burst_left.saturating_sub(1);
                rt.zorder_burst_left == 0 || !rt.config.taskbar.enabled || rt.tb_hidden_temp
            })
            .unwrap_or(true);
            if done {
                KillTimer(hwnd, TIMER_ZORDER_ID);
            }
            0
        }
        WM_TIMER if w_param == TIMER_TICK_ID => {
            with_runtime_mut(|rt| {
                if rt.dragging || rt.resizing {
                    return;
                }
                if rt.pending_data_refresh || rt.pending_theme_refresh {
                    rt.flush_pending_refresh();
                    return;
                }
                rt.tick_count = rt.tick_count.wrapping_add(1);
                let interval = u64::from(rt.config.refresh_interval_sec.clamp(1, 60));
                let mut needs_render = false;
                if rt.tick_count % interval == 0 {
                    let before_rev = rt.last_revisions;
                    let before_day = rt.last_day.clone();
                    let before_active = rt.snap.active_sessions;
                    let before_speed = rt
                        .snap
                        .featured_speed
                        .as_ref()
                        .map(|s| (s.is_live, (s.tok_per_sec * 10.0).round() as i64));
                    rt.refresh_data(false);
                    let after_speed = rt
                        .snap
                        .featured_speed
                        .as_ref()
                        .map(|s| (s.is_live, (s.tok_per_sec * 10.0).round() as i64));
                    needs_render = rt.last_revisions != before_rev
                        || rt.last_day != before_day
                        || rt.snap.active_sessions != before_active
                        || after_speed != before_speed;
                }
                if rt.snap.active_sessions > 0 {
                    rt.pulse_phase = !rt.pulse_phase;
                    needs_render = true;
                } else if rt.pulse_phase {
                    rt.pulse_phase = false;
                    needs_render = true;
                }
                if needs_render {
                    rt.render_all(true);
                } else {
                    rt.sync_taskbar_geometry_and_render(false);
                    rt.sync_floating_geometry_and_render(false);
                }
            });
            0
        }
        WM_SETTINGCHANGE | WM_DISPLAYCHANGE | WM_DPICHANGED => {
            with_runtime_mut(|rt| rt.render_all(true));
            0
        }
        WM_DESTROY => {
            KillTimer(hwnd, TIMER_TICK_ID);
            KillTimer(hwnd, TIMER_ZORDER_ID);
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, w_param, l_param),
    }
}

unsafe extern "system" fn taskbar_wnd_proc(
    hwnd: Hwnd,
    msg: u32,
    w_param: Wparam,
    l_param: Lparam,
) -> Lresult {
    if msg == taskbar_created_msg() {
        with_runtime_mut(|rt| {
            rt.tb_embedded_parent = 0;
            rt.tb_embed_failed = false;
            rt.tb_hidden_temp = true;
        });
        reconcile_taskbar_embed_detached();
        with_runtime_mut(|rt| rt.sync_taskbar_geometry_and_render(true));
        return 0;
    }
    match msg {
        WM_SYSCOMMAND if (w_param & 0xFFF0) == SC_MINIMIZE => 0,
        WM_WINDOWPOSCHANGING => {
            let is_child = (GetWindowLongW(hwnd, GWL_STYLE) as u32 & WS_CHILD) != 0;
            if is_child {
                return 0;
            }
            let allow_hide = with_runtime(|rt| {
                !rt.config.taskbar.enabled || rt.tb_hidden_temp || rt.tb_embedded_parent != 0
            })
            .unwrap_or(true);
            if !allow_hide && l_param != 0 {
                let wp = &mut *(l_param as *mut WindowPos);
                if (wp.flags & SWP_NOZORDER) == 0 && wp.hwnd_insert_after != HWND_TOPMOST {
                    wp.hwnd_insert_after = HWND_TOPMOST;
                }
                wp.flags &= !SWP_HIDEWINDOW;
            }
            0
        }
        WM_ERASEBKGND => {
            let gdi_child = with_runtime(|rt| rt.tb_embedded_parent != 0 && rt.tb_embedded_gdi)
                .unwrap_or(false);
            if gdi_child {
                1
            } else {
                DefWindowProcW(hwnd, msg, w_param, l_param)
            }
        }
        WM_PAINT => {
            let paint_data = with_runtime(|rt| {
                if rt.tb_embedded_parent != 0 && rt.tb_embedded_gdi {
                    let scale = window_scale(hwnd);
                    let is_dark = resolve_theme(&rt.app, rt.config.taskbar.theme);
                    Some((
                        rt.tb_size,
                        scale,
                        is_dark,
                        rt.tb_hovered,
                        rt.pulse_phase,
                        rt.config.taskbar.clone(),
                        rt.snap.clone(),
                    ))
                } else {
                    None
                }
            })
            .flatten();
            if let Some(((w, h), scale, is_dark, hovered, pulse_phase, cfg, snap)) = paint_data {
                let mut ps = PaintStruct {
                    hdc: 0,
                    f_erase: 0,
                    rc_paint: Rect::default(),
                    f_restore: 0,
                    f_inc_update: 0,
                    rgb_reserved: [0; 32],
                };
                let hdc = BeginPaint(hwnd, &mut ps);
                render_taskbar_gdi(
                    hdc,
                    RenderFrame {
                        pos: Point { x: 0, y: 0 },
                        width: w,
                        height: h,
                        scale,
                        dpi_scale: scale,
                        is_dark,
                        hovered,
                        pulse_phase,
                    },
                    &cfg,
                    &snap,
                );
                EndPaint(hwnd, &ps);
                0
            } else {
                DefWindowProcW(hwnd, msg, w_param, l_param)
            }
        }
        WM_MOUSEMOVE => {
            with_runtime_mut(|rt| {
                if !rt.tb_hovered {
                    rt.tb_hovered = true;
                    request_mouse_leave(hwnd);
                    rt.sync_taskbar_geometry_and_render(true);
                }
            });
            0
        }
        WM_MOUSELEAVE => {
            with_runtime_mut(|rt| {
                if rt.tb_hovered {
                    rt.tb_hovered = false;
                    rt.sync_taskbar_geometry_and_render(true);
                }
            });
            0
        }
        WM_LBUTTONUP => {
            if let Some((app, action)) =
                with_runtime(|rt| (rt.app.clone(), rt.config.taskbar.click_action))
            {
                match action {
                    WidgetClickAction::OpenApp => {
                        let _ = show_or_create_main_window(&app);
                    }
                    WidgetClickAction::Refresh => {
                        with_runtime_mut(|rt| {
                            rt.refresh_data(true);
                            rt.render_all(true);
                        });
                    }
                    WidgetClickAction::ToggleOther => {
                        let _ = update_config_in_place(&app, |cfg| {
                            cfg.floating.enabled = !cfg.floating.enabled;
                        });
                    }
                    WidgetClickAction::None => {}
                }
            }
            0
        }
        WM_RBUTTONUP => {
            show_taskbar_menu_detached(hwnd);
            0
        }
        WM_DPICHANGED | WM_DISPLAYCHANGE | WM_SETTINGCHANGE => {
            with_runtime_mut(|rt| rt.sync_taskbar_geometry_and_render(true));
            0
        }
        _ => DefWindowProcW(hwnd, msg, w_param, l_param),
    }
}

unsafe fn in_resize_grip(rt: &Runtime, cursor: Point) -> bool {
    if rt.config.floating.locked || rt.config.floating.click_through {
        return false;
    }
    let grip = (20.0 * window_scale(rt.floating_hwnd)).round() as i32;
    let right = rt.fl_pos.x + rt.fl_size.0;
    let bottom = rt.fl_pos.y + rt.fl_size.1;
    cursor.x >= right - grip && cursor.x <= right && cursor.y >= bottom - grip && cursor.y <= bottom
}

unsafe extern "system" fn floating_wnd_proc(
    hwnd: Hwnd,
    msg: u32,
    w_param: Wparam,
    l_param: Lparam,
) -> Lresult {
    match msg {
        WM_SETCURSOR => {
            let cursor_id = with_runtime(|rt| {
                if rt.dragging || rt.resizing {
                    return None;
                }
                if rt.config.floating.locked || rt.config.floating.click_through {
                    Some(32512usize)
                } else {
                    let mut cur = Point { x: 0, y: 0 };
                    GetCursorPos(&mut cur);
                    if in_resize_grip(rt, cur) {
                        Some(32642) // IDC_SIZENWSE
                    } else {
                        Some(32646) // IDC_SIZEALL
                    }
                }
            })
            .flatten();
            if let Some(id) = cursor_id {
                SetCursor(LoadCursorW(0, id as *const u16));
            }
            1
        }
        WM_MOUSEMOVE => {
            let mut cur = Point { x: 0, y: 0 };
            GetCursorPos(&mut cur);
            let move_to = with_runtime_mut(|rt| {
                if rt.resizing {
                    let dx = cur.x - rt.drag_start_cursor.x;
                    let base_w = rt.resize_start_width.max(120) as f32;
                    let ratio = (base_w + dx as f32) / base_w;
                    let next_scale = (rt.resize_start_scale * ratio).clamp(0.75, 1.6);
                    if (next_scale - rt.config.floating.scale).abs() >= 0.01 {
                        rt.config.floating.scale = next_scale;
                        rt.sync_floating_geometry_and_render(true);
                    }
                    None
                } else if rt.dragging {
                    let dx = cur.x - rt.drag_start_cursor.x;
                    let dy = cur.y - rt.drag_start_cursor.y;
                    if dx.abs() > 3 || dy.abs() > 3 {
                        rt.drag_moved = true;
                    }
                    if rt.drag_moved {
                        let nx = rt.drag_start_win.x + dx;
                        let ny = rt.drag_start_win.y + dy;
                        if nx != rt.fl_pos.x || ny != rt.fl_pos.y {
                            rt.fl_pos = Point { x: nx, y: ny };
                            rt.config.floating.x = Some(nx);
                            rt.config.floating.y = Some(ny);
                            Some((nx, ny))
                        } else {
                            None
                        }
                    } else {
                        None
                    }
                } else if !rt.fl_hovered {
                    rt.fl_hovered = true;
                    request_mouse_leave(hwnd);
                    rt.sync_floating_geometry_and_render(true);
                    None
                } else {
                    None
                }
            })
            .flatten();
            if let Some((nx, ny)) = move_to {
                SetWindowPos(
                    hwnd,
                    0,
                    nx,
                    ny,
                    0,
                    0,
                    SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
            0
        }
        WM_MOUSELEAVE => {
            with_runtime_mut(|rt| {
                if rt.fl_hovered && !rt.dragging && !rt.resizing {
                    rt.fl_hovered = false;
                    rt.sync_floating_geometry_and_render(true);
                }
            });
            0
        }
        WM_LBUTTONDOWN => {
            let mut cur = Point { x: 0, y: 0 };
            GetCursorPos(&mut cur);
            let should_capture = with_runtime_mut(|rt| {
                if rt.config.floating.locked || rt.config.floating.click_through {
                    return false;
                }
                rt.drag_start_cursor = cur;
                rt.drag_start_win = rt.fl_pos;
                rt.drag_moved = false;
                if in_resize_grip(rt, cur) {
                    rt.resizing = true;
                    rt.resize_start_width = rt.fl_size.0;
                    rt.resize_start_scale = rt.config.floating.scale;
                } else {
                    rt.dragging = true;
                }
                true
            })
            .unwrap_or(false);
            if should_capture {
                SetCapture(hwnd);
            }
            0
        }
        WM_LBUTTONUP => {
            enum UpAction {
                None,
                Resize {
                    app: AppHandle,
                    scale: f32,
                },
                Drag {
                    app: AppHandle,
                    moved: bool,
                    pos: PxPoint,
                    size: PxSize,
                },
            }
            let action = with_runtime_mut(|rt| {
                if rt.resizing {
                    rt.resizing = false;
                    UpAction::Resize {
                        app: rt.app.clone(),
                        scale: rt.config.floating.scale,
                    }
                } else if rt.dragging {
                    rt.dragging = false;
                    let moved = rt.drag_moved;
                    rt.drag_moved = false;
                    UpAction::Drag {
                        app: rt.app.clone(),
                        moved,
                        pos: PxPoint {
                            x: rt.fl_pos.x,
                            y: rt.fl_pos.y,
                        },
                        size: PxSize {
                            width: rt.fl_size.0,
                            height: rt.fl_size.1,
                        },
                    }
                } else {
                    UpAction::None
                }
            })
            .unwrap_or(UpAction::None);

            // ReleaseCapture synchronously sends WM_CAPTURECHANGED — call it ONLY
            // after RUNTIME's borrow has been completely dropped.
            match action {
                UpAction::Resize { app, scale } => {
                    ReleaseCapture();
                    update_floating_scale(&app, scale);
                }
                UpAction::Drag {
                    app,
                    moved,
                    pos,
                    size,
                } => {
                    ReleaseCapture();
                    if moved {
                        let areas = enum_work_areas();
                        let snap_px = with_runtime(|rt| {
                            if rt.config.floating.snap_to_edges {
                                12
                            } else {
                                0
                            }
                        })
                        .unwrap_or(12);
                        let snapped = snap_and_clamp_floating(pos, size, &areas, snap_px);
                        with_runtime_mut(|rt| {
                            rt.fl_pos = Point {
                                x: snapped.x,
                                y: snapped.y,
                            };
                            rt.config.floating.x = Some(snapped.x);
                            rt.config.floating.y = Some(snapped.y);
                        });
                        SetWindowPos(
                            hwnd,
                            0,
                            snapped.x,
                            snapped.y,
                            0,
                            0,
                            SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                        );
                        update_floating_position(&app, snapped.x, snapped.y);
                    }
                }
                UpAction::None => {}
            }
            with_runtime_mut(|rt| rt.flush_pending_refresh());
            0
        }
        WM_CAPTURECHANGED => {
            enum Persist {
                None,
                Scale(AppHandle, f32),
                Pos(AppHandle, i32, i32),
            }
            let persist = with_runtime_mut(|rt| {
                if rt.resizing {
                    rt.resizing = false;
                    Persist::Scale(rt.app.clone(), rt.config.floating.scale)
                } else if rt.dragging {
                    rt.dragging = false;
                    if rt.drag_moved {
                        rt.drag_moved = false;
                        Persist::Pos(rt.app.clone(), rt.fl_pos.x, rt.fl_pos.y)
                    } else {
                        Persist::None
                    }
                } else {
                    Persist::None
                }
            })
            .unwrap_or(Persist::None);
            match persist {
                Persist::Scale(app, scale) => update_floating_scale(&app, scale),
                Persist::Pos(app, x, y) => update_floating_position(&app, x, y),
                Persist::None => {}
            }
            with_runtime_mut(|rt| rt.flush_pending_refresh());
            0
        }
        WM_LBUTTONDBLCLK => {
            if let Some((app, action)) =
                with_runtime(|rt| (rt.app.clone(), rt.config.floating.click_action))
            {
                match action {
                    WidgetClickAction::OpenApp => {
                        let _ = show_or_create_main_window(&app);
                    }
                    WidgetClickAction::Refresh => {
                        with_runtime_mut(|rt| {
                            rt.refresh_data(true);
                            rt.render_all(true);
                        });
                    }
                    WidgetClickAction::ToggleOther => {
                        let _ = update_config_in_place(&app, |cfg| {
                            cfg.taskbar.enabled = !cfg.taskbar.enabled;
                        });
                    }
                    WidgetClickAction::None => {}
                }
            }
            0
        }
        WM_RBUTTONUP => {
            show_floating_menu_detached(hwnd);
            0
        }
        WM_DPICHANGED | WM_DISPLAYCHANGE | WM_SETTINGCHANGE => {
            with_runtime_mut(|rt| rt.sync_floating_geometry_and_render(true));
            0
        }
        _ => DefWindowProcW(hwnd, msg, w_param, l_param),
    }
}

unsafe fn shutdown_inside_thread() {
    let taken = RUNTIME.with(|slot| slot.try_borrow_mut().ok().and_then(|mut g| g.take()));
    if let Some(rt) = taken {
        KillTimer(rt.ctrl_hwnd, TIMER_TICK_ID);
        KillTimer(rt.ctrl_hwnd, TIMER_ZORDER_ID);
        if rt.taskbar_hwnd != 0 {
            if rt.tb_embedded_parent != 0 {
                detach_taskbar_child(rt.taskbar_hwnd);
            }
            DestroyWindow(rt.taskbar_hwnd);
        }
        if rt.floating_hwnd != 0 {
            DestroyWindow(rt.floating_hwnd);
        }
        if rt.ctrl_hwnd != 0 {
            DestroyWindow(rt.ctrl_hwnd);
        }
    }
}

unsafe fn register_classes(h_instance: Hinstance) {
    CLASSES_REGISTERED.get_or_init(|| {
        let arrow = LoadCursorW(0, 32512 as *const u16); // IDC_ARROW
        let hand = LoadCursorW(0, 32649 as *const u16); // IDC_HAND
        let size_all = LoadCursorW(0, 32646 as *const u16); // IDC_SIZEALL

        let ctrl_cls = wide("TokenScopeWidgetCtrl");
        let wc_ctrl = WndClassExW {
            cb_size: std::mem::size_of::<WndClassExW>() as u32,
            style: 0,
            lpfn_wnd_proc: Some(ctrl_wnd_proc),
            cb_cls_extra: 0,
            cb_wnd_extra: 0,
            h_instance,
            h_icon: 0,
            h_cursor: arrow,
            hbr_background: 0,
            lpsz_menu_name: ptr::null(),
            lpsz_class_name: ctrl_cls.as_ptr(),
            h_icon_sm: 0,
        };
        RegisterClassExW(&wc_ctrl);

        let tb_cls = wide("TokenScopeTaskbarWidget");
        let wc_tb = WndClassExW {
            cb_size: std::mem::size_of::<WndClassExW>() as u32,
            style: CS_DBLCLKS,
            lpfn_wnd_proc: Some(taskbar_wnd_proc),
            cb_cls_extra: 0,
            cb_wnd_extra: 0,
            h_instance,
            h_icon: 0,
            h_cursor: hand,
            hbr_background: 0,
            lpsz_menu_name: ptr::null(),
            lpsz_class_name: tb_cls.as_ptr(),
            h_icon_sm: 0,
        };
        RegisterClassExW(&wc_tb);

        let fl_cls = wide("TokenScopeFloatingWidget");
        let wc_fl = WndClassExW {
            cb_size: std::mem::size_of::<WndClassExW>() as u32,
            style: CS_DBLCLKS,
            lpfn_wnd_proc: Some(floating_wnd_proc),
            cb_cls_extra: 0,
            cb_wnd_extra: 0,
            h_instance,
            h_icon: 0,
            h_cursor: size_all,
            hbr_background: 0,
            lpsz_menu_name: ptr::null(),
            lpsz_class_name: fl_cls.as_ptr(),
            h_icon_sm: 0,
        };
        RegisterClassExW(&wc_fl);
    });
}

fn run_widget_thread(app: AppHandle, initial: WidgetsConfig) {
    unsafe {
        let mut token: usize = 0;
        let startup = GdiplusStartupInput {
            gdiplus_version: 1,
            debug_event_callback: ptr::null_mut(),
            suppress_background_thread: 0,
            suppress_external_codecs: 0,
        };
        if GdiplusStartup(&mut token, &startup, ptr::null_mut()) != 0 {
            mark_widget_thread_exited();
            return;
        }

        let h_instance = GetModuleHandleW(ptr::null());
        register_classes(h_instance);
        let _ = taskbar_created_msg();

        let ctrl_cls = wide("TokenScopeWidgetCtrl");
        let ctrl_title = wide("TokenScopeWidgetCtrl");
        let ctrl_hwnd = CreateWindowExW(
            0,
            ctrl_cls.as_ptr(),
            ctrl_title.as_ptr(),
            0,
            0,
            0,
            0,
            0,
            HWND_MESSAGE,
            0,
            h_instance,
            ptr::null_mut(),
        );
        if ctrl_hwnd == 0 {
            GdiplusShutdown(token);
            mark_widget_thread_exited();
            return;
        }

        let taskbar_hwnd = create_taskbar_window(0, false).unwrap_or(0);

        let fl_cls = wide("TokenScopeFloatingWidget");
        let fl_title = wide("TokenScope Monitor");
        let floating_hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
            fl_cls.as_ptr(),
            fl_title.as_ptr(),
            WS_POPUP,
            0,
            0,
            240,
            140,
            0,
            0,
            h_instance,
            ptr::null_mut(),
        );

        let mut rt = Runtime {
            app,
            config: initial,
            snap: WidgetTelemetrySnapshot::default(),
            ctrl_hwnd,
            taskbar_hwnd,
            floating_hwnd,
            last_revisions: None,
            last_day: String::new(),
            tick_count: 0,
            pulse_phase: false,
            tb_hovered: false,
            fl_hovered: false,
            tb_pos: Point { x: 0, y: 0 },
            tb_size: (0, 0),
            fl_pos: Point { x: 0, y: 0 },
            fl_size: (0, 0),
            dragging: false,
            resizing: false,
            drag_moved: false,
            drag_start_cursor: Point { x: 0, y: 0 },
            drag_start_win: Point { x: 0, y: 0 },
            resize_start_width: 0,
            resize_start_scale: 1.0,
            zorder_burst_left: 0,
            tb_hidden_temp: false,
            tb_embedded_parent: 0,
            tb_embedded_gdi: false,
            tb_embed_failed: false,
            tb_gdi_rgn_key: (0, 0, 0, 0),
            tb_lwa_alpha: 0,
            tb_blur_key: None,
            fl_blur_key: None,
            pending_data_refresh: false,
            pending_theme_refresh: false,
            store_cache: WidgetStoreCache::default(),
        };
        rt.refresh_data(true);
        rt.render_all(true);

        RUNTIME.with(|slot| *slot.borrow_mut() = Some(rt));
        control().ctrl_hwnd.store(ctrl_hwnd, Ordering::SeqCst);
        if control().shutdown_requested.load(Ordering::SeqCst) {
            PostMessageW(ctrl_hwnd, WM_APP_SHUTDOWN, 0, 0);
        }
        reconcile_taskbar_embed_detached();
        with_runtime_mut(|rt| rt.sync_taskbar_geometry_and_render(true));
        if control().pending.lock().ok().is_some_and(|p| p.is_some()) {
            PostMessageW(ctrl_hwnd, WM_APP_APPLY, 0, 0);
        }
        SetTimer(ctrl_hwnd, TIMER_TICK_ID, TIMER_TICK_MS, 0);
        let fg_hook = SetWinEventHook(
            EVENT_SYSTEM_FOREGROUND,
            EVENT_SYSTEM_FOREGROUND,
            0,
            foreground_event_proc,
            0,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        );
        let min_hook = SetWinEventHook(
            EVENT_SYSTEM_MINIMIZESTART,
            EVENT_SYSTEM_MINIMIZEEND,
            0,
            foreground_event_proc,
            0,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        );

        let mut msg: Msg = std::mem::zeroed();
        while GetMessageW(&mut msg, 0, 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        if min_hook != 0 {
            UnhookWinEvent(min_hook);
        }
        if fg_hook != 0 {
            UnhookWinEvent(fg_hook);
        }

        control()
            .ctrl_hwnd
            .compare_exchange(ctrl_hwnd, 0, Ordering::SeqCst, Ordering::SeqCst)
            .ok();
        RUNTIME.with(|slot| {
            let _ = slot.borrow_mut().take();
        });
        clear_surface_cache();
        GdiplusShutdown(token);
        mark_widget_thread_exited();
    }
}

pub(crate) fn apply_config(app: AppHandle, config: WidgetsConfig) {
    let ctrl = control();
    let hwnd = ctrl.ctrl_hwnd.load(Ordering::SeqCst);
    if hwnd != 0 {
        if let Ok(mut pending) = ctrl.pending.lock() {
            *pending = Some((app, config));
        }
        unsafe {
            PostMessageW(hwnd, WM_APP_APPLY, 0, 0);
        }
        return;
    }

    if !config.any_enabled() {
        return;
    }
    let mut running = match ctrl.running.lock() {
        Ok(guard) => guard,
        Err(_) => return,
    };
    if *running {
        if let Ok(mut pending) = ctrl.pending.lock() {
            *pending = Some((app, config));
        }
        return;
    }
    *running = true;
    ctrl.shutdown_requested.store(false, Ordering::SeqCst);
    if let Ok(mut done) = ctrl.exited.0.lock() {
        *done = false;
    }
    drop(running);

    match thread::Builder::new()
        .name("tokenscope-widgets".into())
        .spawn(move || run_widget_thread(app, config))
    {
        Ok(handle) => {
            if let Ok(mut slot) = ctrl.join_handle.lock() {
                *slot = Some(handle);
            }
        }
        Err(_) => {
            mark_widget_thread_exited();
        }
    }
}

pub(crate) fn notify_theme_changed() {
    let hwnd = control().ctrl_hwnd.load(Ordering::SeqCst);
    if hwnd != 0 {
        unsafe {
            PostMessageW(hwnd, WM_APP_THEME, 0, 0);
        }
    }
}

pub(crate) fn notify_data_changed() {
    let hwnd = control().ctrl_hwnd.load(Ordering::SeqCst);
    if hwnd != 0 {
        unsafe {
            PostMessageW(hwnd, WM_APP_DATA, 0, 0);
        }
    }
}

pub(crate) fn shutdown() {
    let ctrl = control();
    ctrl.shutdown_requested.store(true, Ordering::SeqCst);
    let hwnd = ctrl.ctrl_hwnd.load(Ordering::SeqCst);
    if hwnd != 0 {
        unsafe {
            PostMessageW(hwnd, WM_APP_SHUTDOWN, 0, 0);
        }
    }
    let handle = ctrl.join_handle.lock().ok().and_then(|mut s| s.take());
    if let Some(handle) = handle {
        let (lock, cvar) = &ctrl.exited;
        if let Ok(guard) = lock.lock() {
            let _ = cvar.wait_timeout_while(guard, Duration::from_secs(2), |done| !*done);
        }
        if handle.is_finished() {
            let _ = handle.join();
        }
    }
}
