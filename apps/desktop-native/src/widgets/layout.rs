use super::TaskbarAnchor;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PxRect {
    pub(crate) left: i32,
    pub(crate) top: i32,
    pub(crate) right: i32,
    pub(crate) bottom: i32,
}

impl PxRect {
    pub(crate) fn width(self) -> i32 {
        (self.right - self.left).max(0)
    }

    pub(crate) fn height(self) -> i32 {
        (self.bottom - self.top).max(0)
    }

    pub(crate) fn contains_point(self, x: i32, y: i32) -> bool {
        x >= self.left && x < self.right && y >= self.top && y < self.bottom
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PxPoint {
    pub(crate) x: i32,
    pub(crate) y: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PxSize {
    pub(crate) width: i32,
    pub(crate) height: i32,
}

/// Computes the exact pixel origin for the taskbar overlay strip so it docks
/// cleanly beside the system tray (or left side / custom offset) without
/// overlapping the notification area or running off-screen.
pub(crate) fn compute_taskbar_origin(
    taskbar: PxRect,
    tray: Option<PxRect>,
    widget_size: PxSize,
    anchor: TaskbarAnchor,
    offset_x_px: i32,
    scale: f32,
) -> Option<PxPoint> {
    let tb_w = taskbar.width();
    let tb_h = taskbar.height();
    if tb_w <= 0 || tb_h <= 0 || widget_size.width <= 0 || widget_size.height <= 0 {
        return None;
    }

    let gap = (8.0 * scale).round() as i32;
    let is_horizontal = tb_w >= tb_h;
    if !is_horizontal {
        // Vertical taskbar fallback: anchor inside bottom of taskbar column.
        let x = taskbar.left + ((tb_w - widget_size.width) / 2);
        let max_y = tray.map(|t| t.top - gap).unwrap_or(taskbar.bottom - gap);
        let y = (max_y - widget_size.height).clamp(
            taskbar.top,
            (taskbar.bottom - widget_size.height).max(taskbar.top),
        );
        return Some(PxPoint { x, y });
    }

    let y = taskbar.top + (tb_h - widget_size.height) / 2;
    let tray_left = tray
        .filter(|t| t.left > taskbar.left && t.left <= taskbar.right)
        .map(|t| t.left)
        .unwrap_or(taskbar.right);
    let max_x = (tray_left - gap - widget_size.width).max(taskbar.left + gap);

    let raw_x = match anchor {
        TaskbarAnchor::TrayLeft => tray_left - gap - widget_size.width,
        TaskbarAnchor::BarLeft => taskbar.left + gap,
        TaskbarAnchor::CustomOffset => tray_left - gap - widget_size.width + offset_x_px,
    };

    let clamped_x = raw_x.clamp(taskbar.left + gap, max_x.max(taskbar.left + gap));
    Some(PxPoint { x: clamped_x, y })
}

/// Checks whether the taskbar window appears collapsed (auto-hide active).
pub(crate) fn is_taskbar_collapsed(taskbar: PxRect, monitor: PxRect) -> bool {
    if taskbar.width() <= 0 || taskbar.height() <= 0 {
        return true;
    }
    let visible_w = taskbar.right.min(monitor.right) - taskbar.left.max(monitor.left);
    let visible_h = taskbar.bottom.min(monitor.bottom) - taskbar.top.max(monitor.top);
    visible_w < 16 || visible_h < 16
}

/// Default floating card placement: top-right corner of the primary work area with clean padding.
pub(crate) fn default_floating_origin(work: PxRect, size: PxSize, scale: f32) -> PxPoint {
    let margin = (24.0 * scale).round() as i32;
    PxPoint {
        x: (work.right - size.width - margin).max(work.left + margin),
        y: (work.top + margin).min((work.bottom - size.height).max(work.top)),
    }
}

/// Snaps a floating widget position to monitor work-area edges within `snap_px`
/// and clamps it inside the nearest monitor work area so it is never lost off-screen.
pub(crate) fn snap_and_clamp_floating(
    pos: PxPoint,
    size: PxSize,
    work_areas: &[PxRect],
    snap_px: i32,
) -> PxPoint {
    if work_areas.is_empty() {
        return pos;
    }
    let center_x = pos.x + size.width / 2;
    let center_y = pos.y + size.height / 2;

    let target = work_areas
        .iter()
        .copied()
        .find(|r| r.contains_point(center_x, center_y))
        .unwrap_or_else(|| {
            *work_areas
                .iter()
                .min_by_key(|r| {
                    let rx = (r.left + r.right) / 2;
                    let ry = (r.top + r.bottom) / 2;
                    (i64::from(rx - center_x)).pow(2) + (i64::from(ry - center_y)).pow(2)
                })
                .unwrap_or(&work_areas[0])
        });

    let max_x = (target.right - size.width).max(target.left);
    let max_y = (target.bottom - size.height).max(target.top);
    let mut x = pos.x.clamp(target.left, max_x);
    let mut y = pos.y.clamp(target.top, max_y);

    if (x - target.left).abs() <= snap_px {
        x = target.left;
    } else if (max_x - x).abs() <= snap_px {
        x = max_x;
    }

    if (y - target.top).abs() <= snap_px {
        y = target.top;
    } else if (max_y - y).abs() <= snap_px {
        y = max_y;
    }

    PxPoint { x, y }
}

/// Returns true when the foreground window covers the entire monitor bounds.
pub(crate) fn is_rect_fullscreen(foreground: PxRect, monitor: PxRect) -> bool {
    foreground.left <= monitor.left
        && foreground.top <= monitor.top
        && foreground.right >= monitor.right
        && foreground.bottom >= monitor.bottom
        && foreground.width() > 0
        && foreground.height() > 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn docks_taskbar_strip_beside_tray_without_overlap() {
        let tb = PxRect {
            left: 0,
            top: 1032,
            right: 1920,
            bottom: 1080,
        };
        let tray = PxRect {
            left: 1620,
            top: 1032,
            right: 1920,
            bottom: 1080,
        };
        let size = PxSize {
            width: 280,
            height: 36,
        };
        let p =
            compute_taskbar_origin(tb, Some(tray), size, TaskbarAnchor::TrayLeft, 0, 1.0).unwrap();
        assert_eq!(p.x, 1620 - 8 - 280);
        assert_eq!(p.y, 1032 + 6);

        let left =
            compute_taskbar_origin(tb, Some(tray), size, TaskbarAnchor::BarLeft, 0, 1.0).unwrap();
        assert_eq!(left.x, 8);

        let shifted =
            compute_taskbar_origin(tb, Some(tray), size, TaskbarAnchor::CustomOffset, -100, 1.0)
                .unwrap();
        assert_eq!(shifted.x, 1620 - 8 - 280 - 100);

        let clamped_right =
            compute_taskbar_origin(tb, Some(tray), size, TaskbarAnchor::CustomOffset, 500, 1.0)
                .unwrap();
        assert_eq!(clamped_right.x, 1620 - 8 - 280);
    }

    #[test]
    fn detects_collapsed_auto_hidden_taskbar() {
        let monitor = PxRect {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        };
        let hidden = PxRect {
            left: 0,
            top: 1078,
            right: 1920,
            bottom: 1080,
        };
        let visible = PxRect {
            left: 0,
            top: 1032,
            right: 1920,
            bottom: 1080,
        };
        assert!(is_taskbar_collapsed(hidden, monitor));
        assert!(!is_taskbar_collapsed(visible, monitor));
    }

    #[test]
    fn snaps_and_clamps_floating_widget_across_monitors() {
        let primary = PxRect {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1032,
        };
        let secondary = PxRect {
            left: 1920,
            top: 0,
            right: 3840,
            bottom: 1032,
        };
        let size = PxSize {
            width: 260,
            height: 200,
        };
        let snapped =
            snap_and_clamp_floating(PxPoint { x: 8, y: 10 }, size, &[primary, secondary], 12);
        assert_eq!(snapped, PxPoint { x: 0, y: 0 });

        let recovered = snap_and_clamp_floating(PxPoint { x: 5000, y: 2000 }, size, &[primary], 12);
        assert_eq!(
            recovered,
            PxPoint {
                x: 1920 - 260,
                y: 1032 - 200,
            }
        );
    }

    #[test]
    fn detects_fullscreen_window_bounds() {
        let monitor = PxRect {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        };
        let windowed = PxRect {
            left: 100,
            top: 100,
            right: 1400,
            bottom: 900,
        };
        assert!(is_rect_fullscreen(monitor, monitor));
        assert!(!is_rect_fullscreen(windowed, monitor));
    }
}
