use crate::{dashboard::spawn_dashboard_warmup, native_splash, settings, state::AppLifecycle};
use std::{sync::atomic::Ordering, thread, time::Duration};
use tauri::{
    webview::{PageLoadEvent, WebviewWindowBuilder},
    AppHandle, Manager,
};

pub(crate) const TRAY_OPEN_MENU_ID: &str = "open";
pub(crate) const TRAY_QUIT_MENU_ID: &str = "quit";

pub(crate) fn reveal_window_now(app: &AppHandle) -> Result<(), String> {
    let lifecycle = app.state::<AppLifecycle>();
    lifecycle.main_window_revealed.store(true, Ordering::SeqCst);
    native_splash::close();
    let Some(window) = app.get_webview_window("main") else {
        return Ok(());
    };
    #[cfg(windows)]
    {
        let window_for_ui = window.clone();
        app.run_on_main_thread(move || {
            if let Ok(hwnd) = window_for_ui.hwnd() {
                let scale = window_for_ui.scale_factor().unwrap_or(1.0);
                // Repair minimized/off-screen/corrupted placement before tao's show()/set_always_on_top()
                // can rewrite GWL_STYLE and drop WS_MINIMIZE on an unsynced HWND.
                unsafe {
                    win_recovery::restore_window_geometry_if_needed(hwnd.0 as isize, scale);
                }
            }
            let _ = window_for_ui.unminimize();
            let _ = window_for_ui.show();
            let _ = window_for_ui.set_always_on_top(true);
            let _ = window_for_ui.set_focus();
            let _ = window_for_ui.set_always_on_top(false);
        })
        .map_err(|e| format!("调度显示 TokenScope 窗口失败：{e}"))
    }
    #[cfg(not(windows))]
    {
        window
            .unminimize()
            .map_err(|e| format!("还原 TokenScope 窗口失败：{e}"))?;
        window
            .show()
            .map_err(|e| format!("显示 TokenScope 窗口失败：{e}"))?;
        let _ = window.set_always_on_top(true);
        let _ = window.set_focus();
        let _ = window.set_always_on_top(false);
        Ok(())
    }
}

#[tauri::command]
pub(crate) fn reveal_main_window(app: AppHandle) -> Result<(), String> {
    reveal_window_now(&app)
}

pub(crate) fn show_or_create_main_window(app: &AppHandle) -> Result<(), String> {
    if app.get_webview_window("main").is_some() {
        return reveal_window_now(app);
    }

    let lifecycle = app.state::<AppLifecycle>();
    let generation = lifecycle
        .main_window_generation
        .fetch_add(1, Ordering::SeqCst)
        + 1;
    lifecycle
        .main_window_revealed
        .store(false, Ordering::SeqCst);
    let is_dark = settings::resolve_is_dark(app);
    native_splash::show(is_dark);

    let config = app
        .config()
        .app
        .windows
        .iter()
        .find(|window| window.label == "main")
        .ok_or_else(|| "Tauri 配置中缺少 main 窗口".to_string())?;

    let handle_for_load = app.clone();
    let built = WebviewWindowBuilder::from_config(app, config)
        .and_then(|builder| {
            let builder = builder.background_color(settings::canvas_color(is_dark));
            let builder = if cfg!(windows) {
                builder.visible(false).decorations(false)
            } else {
                builder
            };
            builder
                .on_page_load(move |window, payload| {
                    if !matches!(payload.event(), PageLoadEvent::Finished) {
                        return;
                    }
                    let app_handle = window.app_handle().clone();
                    thread::spawn(move || {
                        thread::sleep(Duration::from_millis(1500));
                        let lifecycle = app_handle.state::<AppLifecycle>();
                        if lifecycle.main_window_generation.load(Ordering::SeqCst) == generation
                            && !lifecycle.main_window_revealed.load(Ordering::SeqCst)
                        {
                            let _ = reveal_window_now(&app_handle);
                        }
                    });
                })
                .build()
        })
        .map_err(|e| {
            native_splash::close();
            format!("创建 TokenScope 窗口失败：{e}")
        })?;

    if !cfg!(windows) {
        let _ = built.center();
        let _ = built.show();
        let _ = built.unminimize();
        let _ = built.set_focus();
    } else {
        // Safety deadline in case WebView2 navigation stalls before PageLoadEvent::Finished.
        thread::spawn(move || {
            thread::sleep(Duration::from_secs(12));
            let lifecycle = handle_for_load.state::<AppLifecycle>();
            if lifecycle.main_window_generation.load(Ordering::SeqCst) == generation
                && !lifecycle.main_window_revealed.load(Ordering::SeqCst)
            {
                let _ = reveal_window_now(&handle_for_load);
            }
        });
    }

    spawn_dashboard_warmup(app.clone());
    Ok(())
}

pub(crate) fn build_tray(app: &mut tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    crate::tray::build_tray(app)
}

#[cfg(any(windows, test))]
pub(crate) mod win_recovery {
    #[repr(C)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(super) struct Point {
        pub(super) x: i32,
        pub(super) y: i32,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(crate) struct Rect {
        pub(super) left: i32,
        pub(super) top: i32,
        pub(super) right: i32,
        pub(super) bottom: i32,
    }

    const MIN_VALID_WINDOW_WIDTH: i32 = 400;
    const MIN_VALID_WINDOW_HEIGHT: i32 = 300;
    const MIN_VISIBLE_OVERLAP_X: i32 = 120;
    const MIN_VISIBLE_OVERLAP_Y: i32 = 60;
    const MINIMIZED_COORD_SENTINEL: i32 = -30_000;
    const DEFAULT_WINDOW_WIDTH: f64 = 1200.0;
    const DEFAULT_WINDOW_HEIGHT: f64 = 800.0;

    fn overlap_len(a_start: i32, a_end: i32, b_start: i32, b_end: i32) -> i32 {
        (a_end.min(b_end) - a_start.max(b_start)).max(0)
    }

    fn overlap_area(a: Rect, b: Rect) -> i64 {
        let w = i64::from(overlap_len(a.left, a.right, b.left, b.right));
        let h = i64::from(overlap_len(a.top, a.bottom, b.top, b.bottom));
        w * h
    }

    pub(super) fn rect_is_valid(rect: Rect, monitors: &[Rect]) -> bool {
        if rect.left <= MINIMIZED_COORD_SENTINEL || rect.top <= MINIMIZED_COORD_SENTINEL {
            return false;
        }
        let width = rect.right.saturating_sub(rect.left);
        let height = rect.bottom.saturating_sub(rect.top);
        if width < MIN_VALID_WINDOW_WIDTH || height < MIN_VALID_WINDOW_HEIGHT {
            return false;
        }
        if monitors.is_empty() {
            return true;
        }
        monitors.iter().any(|work| {
            overlap_len(rect.left, rect.right, work.left, work.right) >= MIN_VISIBLE_OVERLAP_X
                && overlap_len(rect.top, rect.bottom, work.top, work.bottom)
                    >= MIN_VISIBLE_OVERLAP_Y
        })
    }

    pub(super) fn pick_target_monitor(rect: Rect, monitors: &[(Rect, bool)]) -> Option<Rect> {
        monitors
            .iter()
            .filter_map(|(work, _)| {
                let area = overlap_area(rect, *work);
                (area > 0).then_some((area, *work))
            })
            .max_by_key(|(area, _)| *area)
            .map(|(_, work)| work)
            .or_else(|| {
                monitors
                    .iter()
                    .find(|(_, is_primary)| *is_primary)
                    .map(|(work, _)| *work)
            })
            .or_else(|| monitors.first().map(|(work, _)| *work))
    }

    pub(super) fn centered_work_rect(work: Rect, scale_factor: f64) -> Rect {
        let scale = if scale_factor.is_finite() && scale_factor > 0.0 {
            scale_factor
        } else {
            1.0
        };
        let work_w = work
            .right
            .saturating_sub(work.left)
            .max(MIN_VALID_WINDOW_WIDTH);
        let work_h = work
            .bottom
            .saturating_sub(work.top)
            .max(MIN_VALID_WINDOW_HEIGHT);
        let w =
            ((DEFAULT_WINDOW_WIDTH * scale).round() as i32).clamp(MIN_VALID_WINDOW_WIDTH, work_w);
        let h =
            ((DEFAULT_WINDOW_HEIGHT * scale).round() as i32).clamp(MIN_VALID_WINDOW_HEIGHT, work_h);
        let left = work.left + (work_w - w) / 2;
        let top = work.top + (work_h - h) / 2;
        Rect {
            left,
            top,
            right: left + w,
            bottom: top + h,
        }
    }

    #[cfg(windows)]
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct WindowPlacement {
        length: u32,
        flags: u32,
        show_cmd: u32,
        pt_min_position: Point,
        pt_max_position: Point,
        rc_normal_position: Rect,
    }

    #[cfg(windows)]
    #[repr(C)]
    struct MonitorInfo {
        cb_size: u32,
        rc_monitor: Rect,
        rc_work: Rect,
        dw_flags: u32,
    }

    #[cfg(windows)]
    const SW_HIDE: u32 = 0;
    #[cfg(windows)]
    const SW_SHOWNORMAL: u32 = 1;
    #[cfg(windows)]
    const SW_SHOWMINIMIZED: u32 = 2;
    #[cfg(windows)]
    const SW_RESTORE: i32 = 9;
    #[cfg(windows)]
    const SWP_NOZORDER: u32 = 0x0004;
    #[cfg(windows)]
    const SWP_NOACTIVATE: u32 = 0x0010;
    #[cfg(windows)]
    const SWP_FRAMECHANGED: u32 = 0x0020;
    #[cfg(windows)]
    const MONITORINFOF_PRIMARY: u32 = 1;

    #[cfg(windows)]
    extern "system" {
        pub(crate) fn EnumDisplayMonitors(
            hdc: isize,
            lprc_clip: *const Rect,
            lpfn_enum: unsafe extern "system" fn(isize, isize, *mut Rect, isize) -> i32,
            dw_data: isize,
        ) -> i32;
        fn GetMonitorInfoW(h_monitor: isize, lpmi: *mut MonitorInfo) -> i32;
        fn GetWindowPlacement(h_wnd: isize, lpwndpl: *mut WindowPlacement) -> i32;
        fn SetWindowPlacement(h_wnd: isize, lpwndpl: *const WindowPlacement) -> i32;
        fn GetWindowRect(h_wnd: isize, lp_rect: *mut Rect) -> i32;
        fn SetWindowPos(
            h_wnd: isize,
            h_wnd_insert_after: isize,
            x: i32,
            y: i32,
            cx: i32,
            cy: i32,
            u_flags: u32,
        ) -> i32;
        fn ShowWindow(h_wnd: isize, n_cmd_show: i32) -> i32;
        fn IsIconic(h_wnd: isize) -> i32;
        fn IsZoomed(h_wnd: isize) -> i32;
    }

    #[cfg(windows)]
    unsafe extern "system" fn collect_monitor_cb(
        h_monitor: isize,
        _hdc: isize,
        _rect: *mut Rect,
        data: isize,
    ) -> i32 {
        let monitors = &mut *(data as *mut Vec<(Rect, bool)>);
        let mut info = MonitorInfo {
            cb_size: std::mem::size_of::<MonitorInfo>() as u32,
            rc_monitor: Rect {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            },
            rc_work: Rect {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            },
            dw_flags: 0,
        };
        if GetMonitorInfoW(h_monitor, &mut info) != 0 {
            monitors.push((info.rc_work, (info.dw_flags & MONITORINFOF_PRIMARY) != 0));
        }
        1
    }

    #[cfg(windows)]
    unsafe fn enumerate_monitor_work_areas() -> Vec<(Rect, bool)> {
        let mut monitors = Vec::new();
        let data = (&mut monitors as *mut Vec<(Rect, bool)>) as isize;
        let _ = EnumDisplayMonitors(0, std::ptr::null(), collect_monitor_cb, data);
        monitors
    }

    #[cfg(windows)]
    pub(super) unsafe fn restore_window_geometry_if_needed(hwnd: isize, scale_factor: f64) {
        if hwnd == 0 {
            return;
        }
        let mut wp = WindowPlacement {
            length: std::mem::size_of::<WindowPlacement>() as u32,
            flags: 0,
            show_cmd: SW_SHOWNORMAL,
            pt_min_position: Point { x: 0, y: 0 },
            pt_max_position: Point { x: 0, y: 0 },
            rc_normal_position: Rect {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            },
        };
        if GetWindowPlacement(hwnd, &mut wp) == 0 {
            return;
        }
        let is_iconic = IsIconic(hwnd) != 0;
        let is_zoomed = IsZoomed(hwnd) != 0;
        let mut current_rect = Rect {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        let has_current = GetWindowRect(hwnd, &mut current_rect) != 0;
        let monitors = enumerate_monitor_work_areas();
        let work_rects: Vec<Rect> = monitors.iter().map(|(work, _)| *work).collect();
        let normal_valid = rect_is_valid(wp.rc_normal_position, &work_rects);
        let current_invalid =
            !is_iconic && !is_zoomed && has_current && !rect_is_valid(current_rect, &work_rects);

        if !normal_valid || current_invalid {
            let fallback_work = Rect {
                left: 0,
                top: 0,
                right: 1920,
                bottom: 1032,
            };
            let target_work =
                pick_target_monitor(wp.rc_normal_position, &monitors).unwrap_or(fallback_work);
            let target = centered_work_rect(target_work, scale_factor);
            if !normal_valid {
                wp.rc_normal_position = target;
            }
            if is_iconic
                || wp.show_cmd == SW_SHOWMINIMIZED
                || wp.show_cmd == SW_HIDE
                || current_invalid
            {
                wp.show_cmd = SW_SHOWNORMAL;
            }
            let _ = SetWindowPlacement(hwnd, &wp);
            if !is_zoomed && wp.show_cmd == SW_SHOWNORMAL {
                let _ = SetWindowPos(
                    hwnd,
                    0,
                    target.left,
                    target.top,
                    target.right - target.left,
                    target.bottom - target.top,
                    SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
                );
            }
            if is_iconic {
                let _ = ShowWindow(hwnd, SW_RESTORE);
            }
        } else if is_iconic {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }
    }

    #[cfg(test)]
    mod tests {
        use super::{centered_work_rect, pick_target_monitor, rect_is_valid, Rect};

        fn rect(left: i32, top: i32, right: i32, bottom: i32) -> Rect {
            Rect {
                left,
                top,
                right,
                bottom,
            }
        }

        #[test]
        fn rejects_minimized_sentinel_tiny_and_offscreen_rects() {
            let monitors = [rect(-1920, 0, 0, 1032), rect(0, 0, 1920, 1032)];
            // Actual corrupted state observed when tao cleared WS_MINIMIZE.
            assert!(!rect_is_valid(
                rect(-32000, -32000, -31840, -31972),
                &monitors
            ));
            // Collapsed below sane minimum even if on screen.
            assert!(!rect_is_valid(rect(100, 100, 260, 128), &monitors));
            // Unplugged monitor area outside virtual screen.
            assert!(!rect_is_valid(rect(2200, 100, 3400, 900), &monitors));
            // Barely clipping edge (less than 120px wide overlap).
            assert!(!rect_is_valid(rect(1850, 100, 3050, 900), &monitors));
            // Normal window on primary or secondary monitor.
            assert!(rect_is_valid(rect(360, 116, 1560, 916), &monitors));
            assert!(rect_is_valid(rect(-1600, 100, -400, 900), &monitors));
        }

        #[test]
        fn picks_primary_monitor_and_centers_clamped_to_work_area() {
            let secondary = rect(-1920, 0, 0, 1032);
            let primary = rect(0, 0, 1920, 1032);
            let monitors = [(secondary, false), (primary, true)];
            let target_work =
                pick_target_monitor(rect(-32000, -32000, -31840, -31972), &monitors).unwrap();
            assert_eq!(target_work, primary);
            assert_eq!(
                centered_work_rect(target_work, 1.0),
                rect(360, 116, 1560, 916)
            );
            // High DPI larger than monitor work area clamps cleanly inside work area.
            assert_eq!(centered_work_rect(target_work, 2.0), rect(0, 0, 1920, 1032));
        }
    }
}
