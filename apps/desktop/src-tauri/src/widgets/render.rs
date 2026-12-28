use super::{
    data::{
        compact_tokens, format_countdown_short, format_money, format_rate, QuotaItem,
        WidgetTelemetrySnapshot,
    },
    FloatingLayout, FloatingWidgetConfig, TaskbarWidgetConfig, WidgetAccentColor, WidgetBackdrop,
    WidgetMetric,
};
use std::{cell::RefCell, ffi::c_void, ops::Deref, ptr};

const PIXEL_FORMAT_32BPP_PARGB: i32 = 11 | (32 << 8) | 0x0004_0000 | 0x0008_0000 | 0x0002_0000;
const UNIT_PIXEL: i32 = 2;
const LINE_CAP_ROUND: i32 = 2;
const LINE_JOIN_ROUND: i32 = 2;
const SMOOTHING_MODE_ANTI_ALIAS: i32 = 4;
const TEXT_RENDERING_ANTI_ALIAS_GRID_FIT: i32 = 3;
const FONT_STYLE_REGULAR: i32 = 0;
const FONT_STYLE_BOLD: i32 = 1;
const STRING_ALIGN_NEAR: i32 = 0;
const STRING_ALIGN_CENTER: i32 = 1;
const STRING_ALIGN_FAR: i32 = 2;
const STRING_FORMAT_FLAGS_NO_WRAP: i32 = 0x0000_1000;
const FILL_MODE_ALTERNATE: i32 = 0;
const WRAP_MODE_TILE_FLIP_X: i32 = 1;
const BI_RGB: u32 = 0;
const DIB_RGB_COLORS: u32 = 0;

pub(crate) type Hwnd = isize;
type Hdc = isize;
type Hbitmap = isize;
type Hgdiobj = isize;

#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct Point {
    pub(crate) x: i32,
    pub(crate) y: i32,
}

#[repr(C)]
struct Size {
    cx: i32,
    cy: i32,
}

#[repr(C)]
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
    bi_xpels_per_meter: i32,
    bi_ypels_per_meter: i32,
    bi_clr_used: u32,
    bi_clr_important: u32,
}

#[repr(C)]
struct BitmapInfo {
    bmi_header: BitmapInfoHeader,
    bmi_colors: [u32; 1],
}

#[repr(C)]
pub(crate) struct GdiplusStartupInput {
    pub(crate) gdiplus_version: u32,
    pub(crate) debug_event_callback: *mut c_void,
    pub(crate) suppress_background_thread: i32,
    pub(crate) suppress_external_codecs: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct RectF {
    x: f32,
    y: f32,
    width: f32,
    height: f32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct PointF {
    x: f32,
    y: f32,
}

#[link(name = "user32")]
extern "system" {
    fn GetDC(h_wnd: Hwnd) -> Hdc;
    fn ReleaseDC(h_wnd: Hwnd, h_dc: Hdc) -> i32;
    fn UpdateLayeredWindow(
        h_wnd: Hwnd,
        hdc_dst: Hdc,
        ppt_dst: *const Point,
        psize: *const Size,
        hdc_src: Hdc,
        ppt_src: *const Point,
        cr_key: u32,
        pblend: *const BlendFunction,
        dw_flags: u32,
    ) -> i32;
}

#[link(name = "gdi32")]
extern "system" {
    fn CreateCompatibleDC(hdc: Hdc) -> Hdc;
    fn DeleteDC(hdc: Hdc) -> i32;
    fn CreateDIBSection(
        hdc: Hdc,
        pbmi: *const BitmapInfo,
        usage: u32,
        ppv_bits: *mut *mut c_void,
        h_section: isize,
        offset: u32,
    ) -> Hbitmap;
    fn SelectObject(hdc: Hdc, h: Hgdiobj) -> Hgdiobj;
    fn DeleteObject(ho: Hgdiobj) -> i32;
    fn BitBlt(
        hdc: Hdc,
        x: i32,
        y: i32,
        cx: i32,
        cy: i32,
        hdc_src: Hdc,
        x1: i32,
        y1: i32,
        rop: u32,
    ) -> i32;
}

const SRCCOPY: u32 = 0x00CC_0020;

#[link(name = "gdiplus")]
extern "system" {
    pub(crate) fn GdiplusStartup(
        token: *mut usize,
        input: *const GdiplusStartupInput,
        output: *mut c_void,
    ) -> i32;
    pub(crate) fn GdiplusShutdown(token: usize);
    fn GdipCreateBitmapFromScan0(
        width: i32,
        height: i32,
        stride: i32,
        format: i32,
        scan0: *mut u8,
        bitmap: *mut *mut c_void,
    ) -> i32;
    fn GdipDisposeImage(image: *mut c_void) -> i32;
    fn GdipGetImageGraphicsContext(image: *mut c_void, graphics: *mut *mut c_void) -> i32;
    fn GdipDeleteGraphics(graphics: *mut c_void) -> i32;
    fn GdipSetSmoothingMode(graphics: *mut c_void, mode: i32) -> i32;
    fn GdipSetTextRenderingHint(graphics: *mut c_void, mode: i32) -> i32;
    fn GdipGraphicsClear(graphics: *mut c_void, color: u32) -> i32;
    fn GdipCreateSolidFill(color: u32, brush: *mut *mut c_void) -> i32;
    fn GdipCreateLineBrush(
        point1: *const PointF,
        point2: *const PointF,
        color1: u32,
        color2: u32,
        wrap_mode: i32,
        line_gradient: *mut *mut c_void,
    ) -> i32;
    fn GdipDeleteBrush(brush: *mut c_void) -> i32;
    fn GdipCreatePen1(color: u32, width: f32, unit: i32, pen: *mut *mut c_void) -> i32;
    fn GdipDeletePen(pen: *mut c_void) -> i32;
    fn GdipSetPenStartCap(pen: *mut c_void, cap: i32) -> i32;
    fn GdipSetPenEndCap(pen: *mut c_void, cap: i32) -> i32;
    fn GdipSetPenLineJoin(pen: *mut c_void, join: i32) -> i32;
    fn GdipCreatePath(fill_mode: i32, path: *mut *mut c_void) -> i32;
    fn GdipDeletePath(path: *mut c_void) -> i32;
    fn GdipClosePathFigure(path: *mut c_void) -> i32;
    fn GdipAddPathArc(
        path: *mut c_void,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        start_angle: f32,
        sweep_angle: f32,
    ) -> i32;
    fn GdipAddPathLine(path: *mut c_void, x1: f32, y1: f32, x2: f32, y2: f32) -> i32;
    fn GdipFillPath(graphics: *mut c_void, brush: *mut c_void, path: *mut c_void) -> i32;
    fn GdipDrawPath(graphics: *mut c_void, pen: *mut c_void, path: *mut c_void) -> i32;
    fn GdipDrawLine(
        graphics: *mut c_void,
        pen: *mut c_void,
        x1: f32,
        y1: f32,
        x2: f32,
        y2: f32,
    ) -> i32;
    fn GdipFillEllipse(
        graphics: *mut c_void,
        brush: *mut c_void,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
    ) -> i32;
    fn GdipCreateFontFamilyFromName(
        name: *const u16,
        font_collection: *mut c_void,
        font_family: *mut *mut c_void,
    ) -> i32;
    fn GdipDeleteFontFamily(font_family: *mut c_void) -> i32;
    fn GdipCreateFont(
        font_family: *const c_void,
        em_size: f32,
        style: i32,
        unit: i32,
        font: *mut *mut c_void,
    ) -> i32;
    fn GdipDeleteFont(font: *mut c_void) -> i32;
    fn GdipCreateStringFormat(
        format_attributes: i32,
        language: u16,
        format: *mut *mut c_void,
    ) -> i32;
    fn GdipDeleteStringFormat(format: *mut c_void) -> i32;
    fn GdipSetStringFormatAlign(format: *mut c_void, align: i32) -> i32;
    fn GdipSetStringFormatLineAlign(format: *mut c_void, align: i32) -> i32;
    fn GdipMeasureString(
        graphics: *mut c_void,
        string: *const u16,
        length: i32,
        font: *const c_void,
        layout_rect: *const RectF,
        string_format: *const c_void,
        bounding_box: *mut RectF,
        codepoints_fitted: *mut i32,
        lines_filled: *mut i32,
    ) -> i32;
    fn GdipDrawString(
        graphics: *mut c_void,
        string: *const u16,
        length: i32,
        font: *const c_void,
        layout_rect: *const RectF,
        string_format: *const c_void,
        brush: *const c_void,
    ) -> i32;
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

fn argb(a: u8, r: u8, g: u8, b: u8) -> u32 {
    ((a as u32) << 24) | ((r as u32) << 16) | ((g as u32) << 8) | (b as u32)
}

#[derive(Clone, Copy)]
struct Palette {
    bg: u32,
    border: u32,
    border_hover: u32,
    shadow_rgb: (u8, u8, u8),
    divider: u32,
    track: u32,
    text_primary: u32,
    text_secondary: u32,
    text_muted: u32,
    accent: u32,
    accent_soft: u32,
    accent_end: u32,
    ok: u32,
    warn: u32,
    danger: u32,
    live: u32,
}

impl Palette {
    fn for_theme_with_accent(
        is_dark: bool,
        minimal: bool,
        taskbar: bool,
        accent_color: WidgetAccentColor,
    ) -> Self {
        let mut p = if is_dark {
            Self {
                // Keep base background alpha at 255 so the opacity slider directly
                // controls true transparency (100% slider = genuinely opaque).
                bg: if minimal {
                    argb(255, 14, 17, 24)
                } else if taskbar {
                    argb(255, 22, 26, 36)
                } else {
                    argb(255, 17, 21, 30)
                },
                border: if minimal {
                    argb(40, 255, 255, 255)
                } else {
                    argb(46, 255, 255, 255)
                },
                border_hover: argb(140, 142, 153, 243),
                shadow_rgb: (2, 4, 9),
                divider: argb(32, 255, 255, 255),
                track: argb(30, 255, 255, 255),
                text_primary: argb(255, 243, 245, 248),
                text_secondary: argb(235, 198, 206, 220),
                text_muted: argb(215, 148, 160, 178),
                accent: argb(255, 142, 153, 243),
                accent_soft: argb(44, 94, 106, 210),
                accent_end: argb(255, 94, 106, 210),
                ok: argb(255, 52, 211, 153),
                warn: argb(255, 251, 191, 36),
                danger: argb(255, 248, 113, 113),
                live: argb(255, 16, 185, 129),
            }
        } else {
            Self {
                bg: if minimal {
                    argb(255, 252, 253, 255)
                } else if taskbar {
                    argb(255, 249, 250, 252)
                } else {
                    argb(255, 255, 255, 255)
                },
                border: if minimal {
                    argb(30, 15, 23, 42)
                } else {
                    argb(34, 15, 23, 42)
                },
                border_hover: argb(140, 79, 91, 213),
                shadow_rgb: (15, 23, 42),
                divider: argb(26, 15, 23, 42),
                track: argb(24, 15, 23, 42),
                text_primary: argb(255, 15, 23, 42),
                text_secondary: argb(235, 51, 65, 85),
                text_muted: argb(215, 94, 108, 128),
                accent: argb(255, 79, 91, 213),
                accent_soft: argb(34, 79, 91, 213),
                accent_end: argb(255, 116, 128, 234),
                ok: argb(255, 5, 150, 105),
                warn: argb(255, 217, 119, 6),
                danger: argb(255, 220, 38, 38),
                live: argb(255, 16, 185, 129),
            }
        };
        let (r1, g1, b1, r2, g2, b2) = match (accent_color, is_dark) {
            (WidgetAccentColor::Indigo, true) => (142, 153, 243, 94, 106, 210),
            (WidgetAccentColor::Indigo, false) => (79, 91, 213, 116, 128, 234),
            (WidgetAccentColor::Emerald, true) => (52, 211, 153, 16, 185, 129),
            (WidgetAccentColor::Emerald, false) => (5, 150, 105, 16, 185, 129),
            (WidgetAccentColor::Sky, true) => (56, 189, 248, 14, 165, 233),
            (WidgetAccentColor::Sky, false) => (2, 132, 199, 14, 165, 233),
            (WidgetAccentColor::Amber, true) => (251, 191, 36, 245, 158, 11),
            (WidgetAccentColor::Amber, false) => (217, 119, 6, 245, 158, 11),
            (WidgetAccentColor::Rose, true) => (251, 113, 133, 244, 63, 94),
            (WidgetAccentColor::Rose, false) => (225, 29, 72, 244, 63, 94),
        };
        p.accent = argb(255, r1, g1, b1);
        p.accent_end = argb(255, r2, g2, b2);
        p.accent_soft = argb(if is_dark { 44 } else { 34 }, r1, g1, b1);
        p.border_hover = argb(140, r1, g1, b1);
        p
    }

    fn quota_color(&self, pct: f32) -> u32 {
        if pct <= 10.0 {
            self.danger
        } else if pct <= 25.0 {
            self.warn
        } else {
            self.accent
        }
    }

    fn budget_color(&self, level: &str) -> u32 {
        match level {
            "exceeded" => self.danger,
            "warning" => self.warn,
            _ => self.ok,
        }
    }
}

#[derive(Clone, Copy)]
enum SurfaceSlot {
    Measure,
    Taskbar,
    Floating,
}

#[derive(Default)]
struct SurfaceCache {
    measure: Option<DibSurface>,
    taskbar: Option<DibSurface>,
    floating: Option<DibSurface>,
}

impl SurfaceCache {
    fn slot_mut(&mut self, slot: SurfaceSlot) -> &mut Option<DibSurface> {
        match slot {
            SurfaceSlot::Measure => &mut self.measure,
            SurfaceSlot::Taskbar => &mut self.taskbar,
            SurfaceSlot::Floating => &mut self.floating,
        }
    }
}

thread_local! {
    static SURFACE_CACHE: RefCell<SurfaceCache> = RefCell::new(SurfaceCache::default());
}

struct SurfaceGuard {
    slot: SurfaceSlot,
    surface: Option<DibSurface>,
}

impl SurfaceGuard {
    unsafe fn acquire(slot: SurfaceSlot, width: i32, height: i32) -> Option<Self> {
        let w = width.max(1);
        let h = height.max(1);
        let cached = SURFACE_CACHE.with(|cell| {
            let mut cache = cell.try_borrow_mut().ok()?;
            let entry = cache.slot_mut(slot);
            if entry
                .as_ref()
                .is_some_and(|s| s.width == w && s.height == h)
            {
                entry.take()
            } else {
                None
            }
        });
        let surface = match cached {
            Some(s) => s,
            None => DibSurface::new(w, h)?,
        };
        Some(Self {
            slot,
            surface: Some(surface),
        })
    }
}

impl Deref for SurfaceGuard {
    type Target = DibSurface;
    fn deref(&self) -> &Self::Target {
        self.surface.as_ref().expect("SurfaceGuard holds a surface")
    }
}

impl Drop for SurfaceGuard {
    fn drop(&mut self) {
        if let Some(surface) = self.surface.take() {
            SURFACE_CACHE.with(|cell| {
                if let Ok(mut cache) = cell.try_borrow_mut() {
                    *cache.slot_mut(self.slot) = Some(surface);
                }
            });
        }
    }
}

/// Drops cached GDI+ surfaces before `GdiplusShutdown` runs on the widget thread.
pub(crate) fn clear_surface_cache() {
    SURFACE_CACHE.with(|cell| {
        if let Ok(mut cache) = cell.try_borrow_mut() {
            cache.measure = None;
            cache.taskbar = None;
            cache.floating = None;
        }
    });
}

struct DibSurface {
    screen_dc: Hdc,
    mem_dc: Hdc,
    dib: Hbitmap,
    prev_obj: Hgdiobj,
    bitmap: *mut c_void,
    graphics: *mut c_void,
    width: i32,
    height: i32,
    font_family: *mut c_void,
    fmt_left: *mut c_void,
    fmt_center: *mut c_void,
    fmt_right: *mut c_void,
}

impl DibSurface {
    unsafe fn new(width: i32, height: i32) -> Option<Self> {
        let width = width.max(1);
        let height = height.max(1);
        let screen_dc = GetDC(0);
        let mem_dc = CreateCompatibleDC(screen_dc);
        if mem_dc == 0 {
            ReleaseDC(0, screen_dc);
            return None;
        }
        let bmi = BitmapInfo {
            bmi_header: BitmapInfoHeader {
                bi_size: std::mem::size_of::<BitmapInfoHeader>() as u32,
                bi_width: width,
                bi_height: -height,
                bi_planes: 1,
                bi_bit_count: 32,
                bi_compression: BI_RGB,
                bi_size_image: 0,
                bi_xpels_per_meter: 0,
                bi_ypels_per_meter: 0,
                bi_clr_used: 0,
                bi_clr_important: 0,
            },
            bmi_colors: [0],
        };
        let mut raw_bits: *mut c_void = ptr::null_mut();
        let dib = CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut raw_bits, 0, 0);
        if dib == 0 || raw_bits.is_null() {
            DeleteDC(mem_dc);
            ReleaseDC(0, screen_dc);
            return None;
        }
        let prev_obj = SelectObject(mem_dc, dib);

        let mut bitmap: *mut c_void = ptr::null_mut();
        if GdipCreateBitmapFromScan0(
            width,
            height,
            width * 4,
            PIXEL_FORMAT_32BPP_PARGB,
            raw_bits.cast::<u8>(),
            &mut bitmap,
        ) != 0
            || bitmap.is_null()
        {
            SelectObject(mem_dc, prev_obj);
            DeleteObject(dib);
            DeleteDC(mem_dc);
            ReleaseDC(0, screen_dc);
            return None;
        }

        let mut graphics: *mut c_void = ptr::null_mut();
        if GdipGetImageGraphicsContext(bitmap, &mut graphics) != 0 || graphics.is_null() {
            GdipDisposeImage(bitmap);
            SelectObject(mem_dc, prev_obj);
            DeleteObject(dib);
            DeleteDC(mem_dc);
            ReleaseDC(0, screen_dc);
            return None;
        }
        GdipSetSmoothingMode(graphics, SMOOTHING_MODE_ANTI_ALIAS);
        GdipSetTextRenderingHint(graphics, TEXT_RENDERING_ANTI_ALIAS_GRID_FIT);

        let mut font_family: *mut c_void = ptr::null_mut();
        let primary = wide("Microsoft YaHei UI");
        if GdipCreateFontFamilyFromName(primary.as_ptr(), ptr::null_mut(), &mut font_family) != 0
            || font_family.is_null()
        {
            let fallback = wide("Segoe UI");
            GdipCreateFontFamilyFromName(fallback.as_ptr(), ptr::null_mut(), &mut font_family);
        }

        let fmt_left = make_string_format(STRING_ALIGN_NEAR);
        let fmt_center = make_string_format(STRING_ALIGN_CENTER);
        let fmt_right = make_string_format(STRING_ALIGN_FAR);

        Some(Self {
            screen_dc,
            mem_dc,
            dib,
            prev_obj,
            bitmap,
            graphics,
            width,
            height,
            font_family,
            fmt_left,
            fmt_center,
            fmt_right,
        })
    }

    unsafe fn make_font(&self, px: f32, bold: bool) -> *mut c_void {
        if self.font_family.is_null() {
            return ptr::null_mut();
        }
        let mut font: *mut c_void = ptr::null_mut();
        let style = if bold {
            FONT_STYLE_BOLD
        } else {
            FONT_STYLE_REGULAR
        };
        GdipCreateFont(self.font_family, px, style, UNIT_PIXEL, &mut font);
        font
    }

    unsafe fn measure_text(&self, text: &str, font: *mut c_void) -> f32 {
        if font.is_null() || self.fmt_left.is_null() || text.is_empty() {
            return 0.0;
        }
        let w = wide(text);
        let layout = RectF {
            x: 0.0,
            y: 0.0,
            width: 4000.0,
            height: 200.0,
        };
        let mut bbox = RectF::default();
        GdipMeasureString(
            self.graphics,
            w.as_ptr(),
            (w.len().saturating_sub(1)) as i32,
            font,
            &layout,
            self.fmt_left,
            &mut bbox,
            ptr::null_mut(),
            ptr::null_mut(),
        );
        bbox.width
    }

    unsafe fn draw_text(
        &self,
        text: &str,
        font: *mut c_void,
        rect: RectF,
        format: *mut c_void,
        color: u32,
    ) {
        if font.is_null() || format.is_null() || text.is_empty() {
            return;
        }
        let w = wide(text);
        let mut brush: *mut c_void = ptr::null_mut();
        if GdipCreateSolidFill(color, &mut brush) == 0 && !brush.is_null() {
            GdipDrawString(
                self.graphics,
                w.as_ptr(),
                (w.len().saturating_sub(1)) as i32,
                font,
                &rect,
                format,
                brush,
            );
            GdipDeleteBrush(brush);
        }
    }

    unsafe fn present(&self, hwnd: Hwnd, pos: Point, opacity: f32) -> bool {
        let size = Size {
            cx: self.width,
            cy: self.height,
        };
        let src = Point { x: 0, y: 0 };
        let alpha = (opacity.clamp(0.4, 1.0) * 255.0).round() as u8;
        let blend = BlendFunction {
            blend_op: 0,
            blend_flags: 0,
            source_constant_alpha: alpha,
            alpha_format: 1,
        };
        UpdateLayeredWindow(
            hwnd,
            self.screen_dc,
            &pos,
            &size,
            self.mem_dc,
            &src,
            0,
            &blend,
            2,
        ) != 0
    }
}

impl Drop for DibSurface {
    fn drop(&mut self) {
        unsafe {
            if !self.fmt_left.is_null() {
                GdipDeleteStringFormat(self.fmt_left);
            }
            if !self.fmt_center.is_null() {
                GdipDeleteStringFormat(self.fmt_center);
            }
            if !self.fmt_right.is_null() {
                GdipDeleteStringFormat(self.fmt_right);
            }
            if !self.font_family.is_null() {
                GdipDeleteFontFamily(self.font_family);
            }
            if !self.graphics.is_null() {
                GdipDeleteGraphics(self.graphics);
            }
            if !self.bitmap.is_null() {
                GdipDisposeImage(self.bitmap);
            }
            SelectObject(self.mem_dc, self.prev_obj);
            DeleteObject(self.dib);
            DeleteDC(self.mem_dc);
            ReleaseDC(0, self.screen_dc);
        }
    }
}

unsafe fn make_string_format(align: i32) -> *mut c_void {
    let mut fmt: *mut c_void = ptr::null_mut();
    GdipCreateStringFormat(STRING_FORMAT_FLAGS_NO_WRAP, 0, &mut fmt);
    if !fmt.is_null() {
        GdipSetStringFormatAlign(fmt, align);
        GdipSetStringFormatLineAlign(fmt, STRING_ALIGN_CENTER);
    }
    fmt
}

unsafe fn rounded_rect_path(x: f32, y: f32, w: f32, h: f32, r: f32) -> *mut c_void {
    let r = r.min(w * 0.5).min(h * 0.5).max(0.5);
    let d = r * 2.0;
    let mut path: *mut c_void = ptr::null_mut();
    if GdipCreatePath(FILL_MODE_ALTERNATE, &mut path) != 0 || path.is_null() {
        return ptr::null_mut();
    }
    GdipAddPathArc(path, x, y, d, d, 180.0, 90.0);
    GdipAddPathArc(path, x + w - d, y, d, d, 270.0, 90.0);
    GdipAddPathArc(path, x + w - d, y + h - d, d, d, 0.0, 90.0);
    GdipAddPathArc(path, x, y + h - d, d, d, 90.0, 90.0);
    GdipClosePathFigure(path);
    path
}

unsafe fn fill_round_rect(g: *mut c_void, x: f32, y: f32, w: f32, h: f32, r: f32, color: u32) {
    let path = rounded_rect_path(x, y, w, h, r);
    if path.is_null() {
        return;
    }
    let mut brush: *mut c_void = ptr::null_mut();
    if GdipCreateSolidFill(color, &mut brush) == 0 && !brush.is_null() {
        GdipFillPath(g, brush, path);
        GdipDeleteBrush(brush);
    }
    GdipDeletePath(path);
}

unsafe fn fill_round_rect_gradient(g: *mut c_void, rect: RectF, r: f32, c1: u32, c2: u32) {
    let path = rounded_rect_path(rect.x, rect.y, rect.width, rect.height, r);
    if path.is_null() {
        return;
    }
    let p1 = PointF {
        x: rect.x,
        y: rect.y,
    };
    let p2 = PointF {
        x: rect.x + rect.width,
        y: rect.y + rect.height,
    };
    let mut brush: *mut c_void = ptr::null_mut();
    if GdipCreateLineBrush(&p1, &p2, c1, c2, WRAP_MODE_TILE_FLIP_X, &mut brush) == 0
        && !brush.is_null()
    {
        GdipFillPath(g, brush, path);
        GdipDeleteBrush(brush);
    }
    GdipDeletePath(path);
}

unsafe fn stroke_round_rect(g: *mut c_void, rect: RectF, r: f32, width: f32, color: u32) {
    let path = rounded_rect_path(rect.x, rect.y, rect.width, rect.height, r);
    if path.is_null() {
        return;
    }
    let mut pen: *mut c_void = ptr::null_mut();
    if GdipCreatePen1(color, width, UNIT_PIXEL, &mut pen) == 0 && !pen.is_null() {
        GdipDrawPath(g, pen, path);
        GdipDeletePen(pen);
    }
    GdipDeletePath(path);
}

unsafe fn fill_circle(g: *mut c_void, cx: f32, cy: f32, r: f32, color: u32) {
    let mut brush: *mut c_void = ptr::null_mut();
    if GdipCreateSolidFill(color, &mut brush) == 0 && !brush.is_null() {
        GdipFillEllipse(g, brush, cx - r, cy - r, r * 2.0, r * 2.0);
        GdipDeleteBrush(brush);
    }
}

unsafe fn draw_line(g: *mut c_void, x1: f32, y1: f32, x2: f32, y2: f32, width: f32, color: u32) {
    let mut pen: *mut c_void = ptr::null_mut();
    if GdipCreatePen1(color, width, UNIT_PIXEL, &mut pen) == 0 && !pen.is_null() {
        GdipDrawLine(g, pen, x1, y1, x2, y2);
        GdipDeletePen(pen);
    }
}

struct PillSegment {
    dot_color: Option<u32>,
    label: String,
    value: String,
    value_color: u32,
}

fn build_pill_segments(
    metrics: &[WidgetMetric],
    snap: &WidgetTelemetrySnapshot,
    palette: &Palette,
) -> Vec<PillSegment> {
    let mut segs = Vec::new();
    for &metric in metrics {
        match metric {
            WidgetMetric::TodayTokens => segs.push(PillSegment {
                dot_color: Some(palette.accent),
                label: String::new(),
                value: compact_tokens(snap.today_tokens),
                value_color: palette.text_primary,
            }),
            WidgetMetric::TodayCost => {
                let text = snap
                    .today_cost_microusd
                    .map(|c| format_money(c, &snap.currency))
                    .unwrap_or_else(|| "—".into());
                segs.push(PillSegment {
                    dot_color: None,
                    label: String::new(),
                    value: text,
                    value_color: palette.text_primary,
                });
            }
            WidgetMetric::CacheHitRate => {
                if let Some(hit) = snap.today_cache_hit_rate {
                    segs.push(PillSegment {
                        dot_color: None,
                        label: "缓存".into(),
                        value: format!("{hit:.0}%"),
                        value_color: palette.ok,
                    });
                }
            }
            WidgetMetric::CacheSavings => {
                if let Some(saved) = snap.today_cache_savings_microusd {
                    segs.push(PillSegment {
                        dot_color: None,
                        label: "省".into(),
                        value: format_money(saved, &snap.currency),
                        value_color: palette.ok,
                    });
                }
            }
            WidgetMetric::LowestQuota
            | WidgetMetric::CodexQuota
            | WidgetMetric::AntigravityQuota => {
                if segs
                    .iter()
                    .any(|s| matches!(s.label.as_str(), "Codex" | "AG" | "额"))
                {
                    continue;
                }
                if let Some((source, item)) = snap.lowest_quota_with_source() {
                    let pct = item.remaining_percent.unwrap_or(0.0);
                    segs.push(PillSegment {
                        dot_color: Some(palette.quota_color(pct)),
                        label: source.into(),
                        value: format!("{pct:.0}%"),
                        value_color: palette.quota_color(pct),
                    });
                } else {
                    segs.push(PillSegment {
                        dot_color: None,
                        label: "额".into(),
                        value: "—".into(),
                        value_color: palette.text_muted,
                    });
                }
            }
            WidgetMetric::Budget => {
                if let Some(budget) = &snap.budget {
                    segs.push(PillSegment {
                        dot_color: None,
                        label: "预".into(),
                        value: format!("{:.0}%", budget.percent_used),
                        value_color: palette.budget_color(&budget.alert_level),
                    });
                }
            }
            WidgetMetric::LiveSpeed => {
                if let Some(speed) = &snap.featured_speed {
                    segs.push(PillSegment {
                        dot_color: Some(if speed.is_live || snap.active_sessions > 0 {
                            palette.live
                        } else {
                            palette.text_muted
                        }),
                        label: String::new(),
                        value: format!("{}t/s", format_rate(speed.tok_per_sec)),
                        value_color: if speed.is_live {
                            palette.live
                        } else {
                            palette.text_secondary
                        },
                    });
                } else if snap.active_sessions > 0 {
                    segs.push(PillSegment {
                        dot_color: Some(palette.live),
                        label: String::new(),
                        value: format!("{}活跃", snap.active_sessions),
                        value_color: palette.live,
                    });
                }
            }
            WidgetMetric::DailyTrend | WidgetMetric::ToolBreakdown => {}
        }
    }
    if segs.is_empty() {
        segs.push(PillSegment {
            dot_color: Some(palette.accent),
            label: "TokenScope".into(),
            value: compact_tokens(snap.today_tokens),
            value_color: palette.text_primary,
        });
    }
    segs
}

pub(crate) fn measure_taskbar_size(
    cfg: &TaskbarWidgetConfig,
    snap: &WidgetTelemetrySnapshot,
    taskbar_height_px: i32,
    scale: f32,
    is_dark: bool,
) -> (i32, i32) {
    let font_scale = scale * cfg.scale.clamp(0.8, 1.3);
    let height = (taskbar_height_px - (10.0 * scale).round() as i32)
        .max((26.0 * scale).round() as i32)
        .min((42.0 * scale).round() as i32);
    let palette = Palette::for_theme_with_accent(is_dark, false, true, cfg.accent);
    let segments = build_pill_segments(&cfg.metrics, snap, &palette);

    unsafe {
        let Some(surface) = SurfaceGuard::acquire(SurfaceSlot::Measure, 8, 8) else {
            return ((220.0 * font_scale).round() as i32, height);
        };
        let font_val = surface.make_font(12.0 * font_scale, true);
        let font_lbl = surface.make_font(10.5 * font_scale, false);
        let mut width = 20.0 * font_scale;
        for (i, seg) in segments.iter().enumerate() {
            if i > 0 {
                width += 13.0 * font_scale;
            }
            if cfg.show_dots && seg.dot_color.is_some() {
                width += 10.0 * font_scale;
            }
            if cfg.show_labels && !seg.label.is_empty() {
                width += surface.measure_text(&seg.label, font_lbl) + 2.0 * font_scale;
            }
            width += surface.measure_text(&seg.value, font_val);
        }
        if !font_val.is_null() {
            GdipDeleteFont(font_val);
        }
        if !font_lbl.is_null() {
            GdipDeleteFont(font_lbl);
        }
        let max_w = (540.0 * scale).round() as i32;
        (
            (width.ceil() as i32)
                .max((64.0 * scale).round() as i32)
                .min(max_w),
            height,
        )
    }
}

#[derive(Clone, Copy)]
pub(crate) struct RenderFrame {
    pub(crate) pos: Point,
    pub(crate) width: i32,
    pub(crate) height: i32,
    pub(crate) scale: f32,
    pub(crate) dpi_scale: f32,
    pub(crate) is_dark: bool,
    pub(crate) hovered: bool,
    pub(crate) pulse_phase: bool,
}

/// Windows 11 DWM clips SetWindowCompositionAttribute blur strictly to
/// DWMWA_WINDOW_CORNER_PREFERENCE (0 / 4 / 8 DIPs). Match the GDI+ card
/// corner radius to that clip radius so blur never pokes past rounded corners.
pub(crate) fn backdrop_corner_radius_px(corner_radius: u8, dpi_scale: f32) -> f32 {
    if corner_radius == 0 {
        0.0
    } else if corner_radius <= 5 {
        4.0 * dpi_scale
    } else {
        8.0 * dpi_scale
    }
}

/// When a backdrop material is active, apply opacity only to the background fill
/// so text, icons, and charts stay crisp.
fn blur_opacity_split(backdrop: WidgetBackdrop, opacity: f32) -> (u8, f32) {
    let clamped = opacity.clamp(0.4, 1.0);
    let factor = match backdrop {
        WidgetBackdrop::None => return (255, clamped),
        WidgetBackdrop::Blur => 0.85,
        WidgetBackdrop::Acrylic => 0.45,
        WidgetBackdrop::Mica => 0.90,
        WidgetBackdrop::MicaAlt => 0.94,
    };
    (
        ((clamped * factor).clamp(0.18, 1.0) * 255.0).round() as u8,
        1.0,
    )
}

fn backdrop_bg_color(base: u32, backdrop: WidgetBackdrop, is_dark: bool, alpha: u8) -> u32 {
    let rgb = match (backdrop, is_dark) {
        (WidgetBackdrop::Mica, false) => 0x00EE_F2_F9,
        (WidgetBackdrop::Mica, true) => 0x0020_23_2C,
        (WidgetBackdrop::MicaAlt, false) => 0x00DC_E2_EE,
        (WidgetBackdrop::MicaAlt, true) => 0x0014_16_1C,
        _ => base & 0x00FF_FFFF,
    };
    rgb | ((alpha as u32) << 24)
}

pub(crate) fn render_taskbar(
    hwnd: Hwnd,
    frame: RenderFrame,
    cfg: &TaskbarWidgetConfig,
    snap: &WidgetTelemetrySnapshot,
) -> bool {
    unsafe {
        let Some(surface) = SurfaceGuard::acquire(SurfaceSlot::Taskbar, frame.width, frame.height)
        else {
            return false;
        };
        let (bg_alpha, present_opacity) = blur_opacity_split(cfg.backdrop, cfg.opacity);
        draw_taskbar_surface(&surface, frame, cfg, snap, false, bg_alpha);
        surface.present(hwnd, frame.pos, present_opacity)
    }
}

pub(crate) fn render_taskbar_gdi(
    dst_hdc: isize,
    frame: RenderFrame,
    cfg: &TaskbarWidgetConfig,
    snap: &WidgetTelemetrySnapshot,
) -> bool {
    if dst_hdc == 0 {
        return false;
    }
    unsafe {
        let Some(surface) = SurfaceGuard::acquire(SurfaceSlot::Taskbar, frame.width, frame.height)
        else {
            return false;
        };
        draw_taskbar_surface(&surface, frame, cfg, snap, true, 255);
        BitBlt(
            dst_hdc,
            0,
            0,
            frame.width,
            frame.height,
            surface.mem_dc,
            0,
            0,
            SRCCOPY,
        ) != 0
    }
}

unsafe fn draw_taskbar_surface(
    surface: &DibSurface,
    frame: RenderFrame,
    cfg: &TaskbarWidgetConfig,
    snap: &WidgetTelemetrySnapshot,
    opaque_gdi: bool,
    bg_alpha: u8,
) {
    let RenderFrame {
        width,
        height,
        scale,
        dpi_scale,
        is_dark,
        hovered,
        pulse_phase,
        ..
    } = frame;
    let palette = Palette::for_theme_with_accent(is_dark, false, true, cfg.accent);
    let segments = build_pill_segments(&cfg.metrics, snap, &palette);
    let font_scale = scale * cfg.scale.clamp(0.8, 1.3);
    let clear_color = if opaque_gdi {
        if is_dark {
            argb(255, 28, 28, 28)
        } else {
            argb(255, 238, 238, 238)
        }
    } else {
        0
    };
    GdipGraphicsClear(surface.graphics, clear_color);

    let w = width as f32;
    let h = height as f32;
    let r = if !opaque_gdi && cfg.backdrop.is_enabled() {
        backdrop_corner_radius_px(cfg.corner_radius, dpi_scale).min(h * 0.49)
    } else {
        (cfg.corner_radius as f32 * scale).min(h * 0.49)
    };
    let bg_color = if opaque_gdi {
        palette.bg
    } else {
        backdrop_bg_color(palette.bg, cfg.backdrop, is_dark, bg_alpha)
    };
    fill_round_rect(
        surface.graphics,
        if !opaque_gdi && cfg.blur_background {
            0.0
        } else {
            0.5
        },
        if !opaque_gdi && cfg.blur_background {
            0.0
        } else {
            0.5
        },
        if !opaque_gdi && cfg.blur_background {
            w
        } else {
            w - 1.0
        },
        if !opaque_gdi && cfg.blur_background {
            h
        } else {
            h - 1.0
        },
        r,
        bg_color,
    );
    if cfg.show_border || hovered {
        stroke_round_rect(
            surface.graphics,
            RectF {
                x: 0.75,
                y: 0.75,
                width: w - 1.5,
                height: h - 1.5,
            },
            r,
            if hovered { 1.25 * scale } else { 0.9 * scale },
            if hovered {
                palette.border_hover
            } else {
                palette.border
            },
        );
    }

    let font_val = surface.make_font(12.0 * font_scale, true);
    let font_lbl = surface.make_font(10.5 * font_scale, false);
    let mut x = 10.0 * font_scale;
    let cy = h * 0.5;
    for (i, seg) in segments.iter().enumerate() {
        if i > 0 {
            let div_x = x + 6.0 * font_scale;
            draw_line(
                surface.graphics,
                div_x,
                h * 0.28,
                div_x,
                h * 0.72,
                1.0,
                palette.divider,
            );
            x += 13.0 * font_scale;
        }
        if cfg.show_dots {
            if let Some(dot) = seg.dot_color {
                let dot_r = if dot == palette.live && pulse_phase {
                    3.2 * font_scale
                } else {
                    2.6 * font_scale
                };
                fill_circle(surface.graphics, x + 3.0 * font_scale, cy, dot_r, dot);
                x += 10.0 * font_scale;
            }
        }
        if cfg.show_labels && !seg.label.is_empty() {
            let lw = surface.measure_text(&seg.label, font_lbl);
            surface.draw_text(
                &seg.label,
                font_lbl,
                RectF {
                    x,
                    y: 0.0,
                    width: lw + 2.0 * font_scale,
                    height: h,
                },
                surface.fmt_left,
                palette.text_muted,
            );
            x += lw + 2.0 * font_scale;
        }
        let vw = surface.measure_text(&seg.value, font_val);
        surface.draw_text(
            &seg.value,
            font_val,
            RectF {
                x,
                y: 0.0,
                width: vw + 2.0 * font_scale,
                height: h,
            },
            surface.fmt_left,
            seg.value_color,
        );
        x += vw;
    }
    if !font_val.is_null() {
        GdipDeleteFont(font_val);
    }
    if !font_lbl.is_null() {
        GdipDeleteFont(font_lbl);
    }
}

pub(crate) fn measure_floating_size(
    cfg: &FloatingWidgetConfig,
    snap: &WidgetTelemetrySnapshot,
    scale: f32,
    is_dark: bool,
) -> (i32, i32) {
    if cfg.layout == FloatingLayout::Compact {
        let palette = Palette::for_theme_with_accent(is_dark, false, false, cfg.accent);
        let segments = build_pill_segments(&cfg.metrics, snap, &palette);
        let height = (36.0 * scale).round() as i32;
        unsafe {
            let Some(surface) = SurfaceGuard::acquire(SurfaceSlot::Measure, 8, 8) else {
                return ((260.0 * scale).round() as i32, height);
            };
            let font_val = surface.make_font(12.5 * scale, true);
            let font_lbl = surface.make_font(10.0 * scale, false);
            let mut content_w = 0.0_f32;
            for (i, seg) in segments.iter().take(4).enumerate() {
                if i > 0 {
                    content_w += 16.0 * scale;
                }
                if seg.dot_color.is_some() {
                    content_w += 8.5 * scale;
                }
                if !seg.label.is_empty() {
                    content_w += surface.measure_text(&seg.label, font_lbl) + 3.0 * scale;
                }
                content_w += surface.measure_text(&seg.value, font_val);
            }
            if !font_val.is_null() {
                GdipDeleteFont(font_val);
            }
            if !font_lbl.is_null() {
                GdipDeleteFont(font_lbl);
            }
            let total_w = content_w + 28.0 * scale;
            return (
                (total_w.ceil() as i32)
                    .max((132.0 * scale).round() as i32)
                    .min((480.0 * scale).round() as i32),
                height,
            );
        }
    }

    let minimal = cfg.layout == FloatingLayout::Minimal;
    let shadow_pad = if cfg.blur_background || minimal {
        0.0
    } else {
        10.0
    };
    let card_w = if minimal { 238.0 } else { 272.0 };
    let mut card_h = if !minimal && cfg.show_header {
        38.0
    } else {
        12.0
    };

    let has_tokens = cfg.metrics.contains(&WidgetMetric::TodayTokens);
    let has_cost = cfg.metrics.contains(&WidgetMetric::TodayCost);
    let has_hit = cfg.metrics.contains(&WidgetMetric::CacheHitRate);
    let has_savings = cfg.metrics.contains(&WidgetMetric::CacheSavings);
    let kpi_count = [has_tokens, has_cost, has_hit, has_savings]
        .into_iter()
        .filter(|&b| b)
        .count();
    if kpi_count > 0 {
        let rows = kpi_count.div_ceil(2);
        card_h += rows as f32 * 44.0 + 4.0;
    }

    if cfg.metrics.contains(&WidgetMetric::Budget) && snap.budget.is_some() {
        card_h += 38.0;
    }

    let codex_count = if cfg.metrics.contains(&WidgetMetric::CodexQuota) {
        snap.codex_quotas.len().min(2)
    } else {
        0
    };
    let ag_count = if cfg.metrics.contains(&WidgetMetric::AntigravityQuota) {
        snap.antigravity_quotas.len().min(4)
    } else {
        0
    };
    let mut quota_groups = 0usize;
    if codex_count > 0 {
        quota_groups += 1;
    }
    if ag_count > 0 {
        quota_groups += 1;
    }
    if quota_groups > 0 {
        card_h += 10.0
            + (codex_count + ag_count) as f32 * 22.0
            + quota_groups as f32 * 18.0
            + if quota_groups == 2 { 4.0 } else { 0.0 };
    }

    if cfg.metrics.contains(&WidgetMetric::LiveSpeed)
        && (snap.featured_speed.is_some() || snap.active_sessions > 0)
    {
        card_h += 28.0;
    }

    if cfg.metrics.contains(&WidgetMetric::ToolBreakdown) && !snap.top_tools.is_empty() {
        card_h += 10.0 + snap.top_tools.len().min(3) as f32 * 18.0;
    }

    if cfg.metrics.contains(&WidgetMetric::DailyTrend) && snap.daily_7d.len() >= 2 {
        card_h += if minimal { 34.0 } else { 54.0 };
    }

    card_h += 12.0; // bottom padding
    (
        ((card_w + shadow_pad * 2.0) * scale).round() as i32,
        ((card_h + shadow_pad * 2.0) * scale).round() as i32,
    )
}

pub(crate) fn render_floating(
    hwnd: Hwnd,
    frame: RenderFrame,
    cfg: &FloatingWidgetConfig,
    snap: &WidgetTelemetrySnapshot,
) {
    if cfg.layout == FloatingLayout::Compact {
        render_floating_compact(hwnd, frame, cfg, snap);
        return;
    }

    let RenderFrame {
        pos,
        width,
        height,
        scale,
        dpi_scale,
        is_dark,
        hovered,
        pulse_phase,
    } = frame;
    let minimal = cfg.layout == FloatingLayout::Minimal;
    let palette = Palette::for_theme_with_accent(is_dark, minimal, false, cfg.accent);
    let now_ms = chrono::Utc::now().timestamp_millis();

    let (mut bg_alpha, mut present_opacity) = blur_opacity_split(cfg.backdrop, cfg.opacity);
    if minimal {
        // Minimal HUD: genuinely translucent background surface while keeping text/bars crisp.
        let base_alpha = if cfg.backdrop.is_enabled() {
            bg_alpha as f32
        } else {
            cfg.opacity.clamp(0.4, 1.0) * 255.0
        };
        bg_alpha = (base_alpha * 0.42).clamp(32.0, 150.0).round() as u8;
        present_opacity = 1.0;
    }

    unsafe {
        let Some(surface) = SurfaceGuard::acquire(SurfaceSlot::Floating, width, height) else {
            return;
        };
        GdipGraphicsClear(surface.graphics, 0);

        let pad = if cfg.blur_background || minimal {
            0.0
        } else {
            10.0 * scale
        };
        let cw = width as f32 - pad * 2.0;
        let ch = height as f32 - pad * 2.0;
        let radius = if cfg.backdrop.is_enabled() {
            backdrop_corner_radius_px(cfg.corner_radius, dpi_scale).min(ch * 0.45)
        } else {
            (cfg.corner_radius as f32 * scale).min(ch * 0.45)
        };

        if !minimal && cfg.show_shadow && !cfg.blur_background {
            let (sr, sg, sb) = palette.shadow_rgb;
            for layer in 0..3 {
                let expand = (3 - layer) as f32 * 2.4 * scale;
                let alpha = if is_dark {
                    16 + layer as u8 * 8
                } else {
                    8 + layer as u8 * 4
                };
                fill_round_rect(
                    surface.graphics,
                    pad - expand * 0.5,
                    pad - expand * 0.25 + 2.0 * scale,
                    cw + expand,
                    ch + expand,
                    radius + expand * 0.3,
                    argb(alpha, sr, sg, sb),
                );
            }
        }

        fill_round_rect(
            surface.graphics,
            pad,
            pad,
            cw,
            ch,
            radius,
            backdrop_bg_color(palette.bg, cfg.backdrop, is_dark, bg_alpha),
        );
        if cfg.show_border || hovered {
            stroke_round_rect(
                surface.graphics,
                RectF {
                    x: pad + 0.5,
                    y: pad + 0.5,
                    width: cw - 1.0,
                    height: ch - 1.0,
                },
                radius,
                if hovered { 1.25 * scale } else { 1.0 * scale },
                if hovered {
                    palette.border_hover
                } else {
                    palette.border
                },
            );
        }

        let f_title = surface.make_font(12.0 * scale, true);
        let f_badge = surface.make_font(9.5 * scale, true);
        let f_kpi_lbl = surface.make_font(10.0 * scale, false);
        let f_kpi_val = surface.make_font(15.5 * scale, true);
        let f_row = surface.make_font(10.5 * scale, false);
        let f_row_b = surface.make_font(10.5 * scale, true);

        let inset_x = if minimal { 12.0 * scale } else { 14.0 * scale };
        let left = pad + inset_x;
        let inner_w = cw - inset_x * 2.0;
        let mut y = pad + 11.0 * scale;

        if !minimal && cfg.show_header {
            // Header bar: mini equalizer mark + brand + active pill
            let mark_x = left;
            let mark_cy = y + 9.0 * scale;
            for (i, bh) in [5.5_f32, 10.5, 7.0].iter().enumerate() {
                fill_round_rect_gradient(
                    surface.graphics,
                    RectF {
                        x: mark_x + i as f32 * 4.0 * scale,
                        y: mark_cy - bh * 0.5 * scale,
                        width: 2.6 * scale,
                        height: bh * scale,
                    },
                    1.3 * scale,
                    palette.accent,
                    palette.accent_end,
                );
            }
            let title_text = if cfg.title.trim().is_empty() {
                "TokenScope"
            } else {
                cfg.title.trim()
            };
            surface.draw_text(
                title_text,
                f_title,
                RectF {
                    x: mark_x + 17.0 * scale,
                    y,
                    width: 150.0 * scale,
                    height: 18.0 * scale,
                },
                surface.fmt_left,
                palette.text_primary,
            );

            if snap.active_sessions > 0 {
                let status_txt = format!("{} 进行中", snap.active_sessions);
                let badge_w = surface.measure_text(&status_txt, f_badge) + 18.0 * scale;
                let badge_x = left + inner_w - badge_w;
                fill_round_rect(
                    surface.graphics,
                    badge_x,
                    y + 1.0 * scale,
                    badge_w,
                    16.0 * scale,
                    8.0 * scale,
                    argb(38, 16, 185, 129),
                );
                fill_circle(
                    surface.graphics,
                    badge_x + 8.0 * scale,
                    y + 9.0 * scale,
                    if pulse_phase {
                        3.0 * scale
                    } else {
                        2.3 * scale
                    },
                    palette.live,
                );
                surface.draw_text(
                    &status_txt,
                    f_badge,
                    RectF {
                        x: badge_x + 13.0 * scale,
                        y: y + 1.0 * scale,
                        width: badge_w - 15.0 * scale,
                        height: 16.0 * scale,
                    },
                    surface.fmt_left,
                    palette.live,
                );
            } else if cfg.click_through {
                surface.draw_text(
                    "穿透",
                    f_badge,
                    RectF {
                        x: left + inner_w - 40.0 * scale,
                        y,
                        width: 40.0 * scale,
                        height: 18.0 * scale,
                    },
                    surface.fmt_right,
                    palette.text_muted,
                );
            } else if cfg.locked {
                surface.draw_text(
                    "已锁定",
                    f_badge,
                    RectF {
                        x: left + inner_w - 48.0 * scale,
                        y,
                        width: 48.0 * scale,
                        height: 18.0 * scale,
                    },
                    surface.fmt_right,
                    palette.text_muted,
                );
            }

            y += 24.0 * scale;
            draw_line(
                surface.graphics,
                left,
                y,
                left + inner_w,
                y,
                1.0,
                palette.divider,
            );
            y += 6.0 * scale;
        }

        // KPI grid
        let mut kpis: Vec<(&str, String, u32)> = Vec::new();
        if cfg.metrics.contains(&WidgetMetric::TodayTokens) {
            kpis.push((
                "今日 Token",
                compact_tokens(snap.today_tokens),
                palette.text_primary,
            ));
        }
        if cfg.metrics.contains(&WidgetMetric::TodayCost) {
            let v = snap
                .today_cost_microusd
                .map(|c| format_money(c, &snap.currency))
                .unwrap_or_else(|| "—".into());
            kpis.push(("今日费用", v, palette.text_primary));
        }
        if cfg.metrics.contains(&WidgetMetric::CacheHitRate) {
            let v = snap
                .today_cache_hit_rate
                .map(|r| format!("{r:.1}%"))
                .unwrap_or_else(|| "—".into());
            kpis.push(("缓存命中率", v, palette.ok));
        }
        if cfg.metrics.contains(&WidgetMetric::CacheSavings) {
            let v = snap
                .today_cache_savings_microusd
                .map(|s| format_money(s, &snap.currency))
                .unwrap_or_else(|| "—".into());
            kpis.push(("缓存节省", v, palette.ok));
        }

        let col_w = (inner_w - 10.0 * scale) * 0.5;
        for (idx, (lbl, val, color)) in kpis.iter().enumerate() {
            let row = idx / 2;
            let col = idx % 2;
            let kx = left + col as f32 * (col_w + 10.0 * scale);
            let ky = y + row as f32 * 44.0 * scale;
            surface.draw_text(
                lbl,
                f_kpi_lbl,
                RectF {
                    x: kx,
                    y: ky,
                    width: col_w,
                    height: 15.0 * scale,
                },
                surface.fmt_left,
                palette.text_muted,
            );
            surface.draw_text(
                val,
                f_kpi_val,
                RectF {
                    x: kx,
                    y: ky + 15.0 * scale,
                    width: col_w,
                    height: 24.0 * scale,
                },
                surface.fmt_left,
                *color,
            );
        }
        if !kpis.is_empty() {
            y += kpis.len().div_ceil(2) as f32 * 44.0 * scale + 2.0 * scale;
        }

        // Budget bar
        if cfg.metrics.contains(&WidgetMetric::Budget) {
            if let Some(budget) = &snap.budget {
                let pct = (budget.percent_used as f32).clamp(0.0, 100.0);
                let color = palette.budget_color(&budget.alert_level);
                surface.draw_text(
                    &budget.label,
                    f_row,
                    RectF {
                        x: left,
                        y,
                        width: inner_w * 0.45,
                        height: 16.0 * scale,
                    },
                    surface.fmt_left,
                    palette.text_secondary,
                );
                let right_txt = format!(
                    "{:.0}% · {}/{}",
                    budget.percent_used,
                    format_money(budget.spent_microusd, &snap.currency),
                    format_money(budget.limit_microusd, &snap.currency)
                );
                surface.draw_text(
                    &right_txt,
                    f_row_b,
                    RectF {
                        x: left + inner_w * 0.35,
                        y,
                        width: inner_w * 0.65,
                        height: 16.0 * scale,
                    },
                    surface.fmt_right,
                    color,
                );
                y += 19.0 * scale;
                draw_progress_bar(
                    surface.graphics,
                    RectF {
                        x: left,
                        y,
                        width: inner_w,
                        height: 4.5 * scale,
                    },
                    pct / 100.0,
                    palette.track,
                    color,
                );
                y += 15.0 * scale;
            }
        }

        // Quotas grouped by software with aligned progress bar columns
        let codex_slice: &[QuotaItem] = if cfg.metrics.contains(&WidgetMetric::CodexQuota) {
            &snap.codex_quotas[..snap.codex_quotas.len().min(2)]
        } else {
            &[]
        };
        let ag_slice: &[QuotaItem] = if cfg.metrics.contains(&WidgetMetric::AntigravityQuota) {
            &snap.antigravity_quotas[..snap.antigravity_quotas.len().min(4)]
        } else {
            &[]
        };
        let mut groups: Vec<(&str, u32, &[QuotaItem], bool)> = Vec::new();
        if !codex_slice.is_empty() {
            groups.push(("Codex 额度", palette.accent, codex_slice, false));
        }
        if !ag_slice.is_empty() {
            groups.push(("Antigravity 额度", palette.ok, ag_slice, true));
        }
        if !groups.is_empty() {
            draw_line(
                surface.graphics,
                left,
                y,
                left + inner_w,
                y,
                1.0,
                palette.divider,
            );
            y += 7.0 * scale;

            let max_right_w = groups
                .iter()
                .flat_map(|(_, _, items, _)| items.iter())
                .map(|item| {
                    let pct = item.remaining_percent.unwrap_or(0.0).clamp(0.0, 100.0);
                    let cd = format_countdown_short(item.reset_at_ms, now_ms);
                    let txt = if cd.is_empty() {
                        format!("{pct:.0}%")
                    } else {
                        format!("{pct:.0}% · {cd}")
                    };
                    surface.measure_text(&txt, f_row_b)
                })
                .fold(44.0 * scale, f32::max)
                .min(104.0 * scale)
                + 4.0 * scale;
            let label_w = if ag_slice.is_empty() {
                44.0 * scale
            } else {
                92.0 * scale
            };
            let bar_x = left + label_w + 4.0 * scale;
            let bar_w = (inner_w - label_w - max_right_w - 10.0 * scale).max(20.0 * scale);

            for (g_idx, (title, dot_color, items, include_pool)) in groups.into_iter().enumerate() {
                if g_idx > 0 {
                    y += 4.0 * scale;
                }
                fill_circle(
                    surface.graphics,
                    left + 3.0 * scale,
                    y + 7.5 * scale,
                    2.6 * scale,
                    dot_color,
                );
                surface.draw_text(
                    title,
                    f_badge,
                    RectF {
                        x: left + 10.0 * scale,
                        y,
                        width: inner_w - 10.0 * scale,
                        height: 15.0 * scale,
                    },
                    surface.fmt_left,
                    palette.text_muted,
                );
                y += 18.0 * scale;

                for item in items {
                    let pct = item.remaining_percent.unwrap_or(0.0).clamp(0.0, 100.0);
                    let color = palette.quota_color(pct);
                    let label = if include_pool {
                        format!("{} {}", item.label, item.window)
                    } else {
                        item.window.clone()
                    };
                    surface.draw_text(
                        &label,
                        f_row,
                        RectF {
                            x: left,
                            y,
                            width: label_w,
                            height: 16.0 * scale,
                        },
                        surface.fmt_left,
                        palette.text_secondary,
                    );
                    draw_progress_bar(
                        surface.graphics,
                        RectF {
                            x: bar_x,
                            y: y + 6.0 * scale,
                            width: bar_w,
                            height: 4.0 * scale,
                        },
                        pct / 100.0,
                        palette.track,
                        color,
                    );
                    let cd = format_countdown_short(item.reset_at_ms, now_ms);
                    let right_txt = if cd.is_empty() {
                        format!("{pct:.0}%")
                    } else {
                        format!("{pct:.0}% · {cd}")
                    };
                    surface.draw_text(
                        &right_txt,
                        f_row_b,
                        RectF {
                            x: left + inner_w - max_right_w,
                            y,
                            width: max_right_w,
                            height: 16.0 * scale,
                        },
                        surface.fmt_right,
                        color,
                    );
                    y += 22.0 * scale;
                }
            }
        }

        // Live speed / active line (privacy-safe: tool + model + speed only)
        if cfg.metrics.contains(&WidgetMetric::LiveSpeed)
            && (snap.featured_speed.is_some() || snap.active_sessions > 0)
        {
            if !minimal {
                fill_round_rect(
                    surface.graphics,
                    left,
                    y,
                    inner_w,
                    22.0 * scale,
                    6.0 * scale,
                    palette.accent_soft,
                );
            }
            let text_inset = if minimal { 0.0 } else { 8.0 * scale };
            if let Some(speed) = &snap.featured_speed {
                let left_txt = if speed.model_label.is_empty() {
                    speed.tool_label.clone()
                } else {
                    format!("{} · {}", speed.tool_label, speed.model_label)
                };
                let mut left_x = left + text_inset;
                if minimal && speed.is_live {
                    fill_circle(
                        surface.graphics,
                        left_x + 3.0 * scale,
                        y + 11.0 * scale,
                        if pulse_phase {
                            3.0 * scale
                        } else {
                            2.3 * scale
                        },
                        palette.live,
                    );
                    left_x += 9.0 * scale;
                }
                surface.draw_text(
                    &left_txt,
                    f_row,
                    RectF {
                        x: left_x,
                        y,
                        width: inner_w * 0.56,
                        height: 22.0 * scale,
                    },
                    surface.fmt_left,
                    palette.text_secondary,
                );
                let rate_txt = format!(
                    "{} ≈ {} t/s",
                    speed.kind_label,
                    format_rate(speed.tok_per_sec)
                );
                surface.draw_text(
                    &rate_txt,
                    f_row_b,
                    RectF {
                        x: left + inner_w * 0.5,
                        y,
                        width: inner_w * 0.5 - text_inset,
                        height: 22.0 * scale,
                    },
                    surface.fmt_right,
                    if speed.is_live {
                        palette.live
                    } else {
                        palette.accent
                    },
                );
            } else {
                surface.draw_text(
                    &format!("{} 个会话正在生成", snap.active_sessions),
                    f_row,
                    RectF {
                        x: left + text_inset,
                        y,
                        width: inner_w - text_inset * 2.0,
                        height: 22.0 * scale,
                    },
                    surface.fmt_left,
                    palette.live,
                );
            }
            y += 28.0 * scale;
        }

        // Tool breakdown
        if cfg.metrics.contains(&WidgetMetric::ToolBreakdown) && !snap.top_tools.is_empty() {
            if !minimal {
                draw_line(
                    surface.graphics,
                    left,
                    y,
                    left + inner_w,
                    y,
                    1.0,
                    palette.divider,
                );
            }
            y += 6.0 * scale;
            for tool in snap.top_tools.iter().take(3) {
                surface.draw_text(
                    &tool.label,
                    f_row,
                    RectF {
                        x: left,
                        y,
                        width: 64.0 * scale,
                        height: 15.0 * scale,
                    },
                    surface.fmt_left,
                    palette.text_secondary,
                );
                draw_progress_bar(
                    surface.graphics,
                    RectF {
                        x: left + 68.0 * scale,
                        y: y + 5.5 * scale,
                        width: inner_w - 122.0 * scale,
                        height: 4.0 * scale,
                    },
                    tool.ratio,
                    palette.track,
                    palette.accent,
                );
                surface.draw_text(
                    &compact_tokens(tool.tokens),
                    f_row_b,
                    RectF {
                        x: left + inner_w - 50.0 * scale,
                        y,
                        width: 50.0 * scale,
                        height: 15.0 * scale,
                    },
                    surface.fmt_right,
                    palette.text_primary,
                );
                y += 18.0 * scale;
            }
        }

        // 7-day sparkline
        if cfg.metrics.contains(&WidgetMetric::DailyTrend) && snap.daily_7d.len() >= 2 {
            if !minimal {
                surface.draw_text(
                    "近 7 日趋势",
                    f_kpi_lbl,
                    RectF {
                        x: left,
                        y: y + 2.0 * scale,
                        width: 80.0 * scale,
                        height: 14.0 * scale,
                    },
                    surface.fmt_left,
                    palette.text_muted,
                );
            }
            draw_sparkline(
                surface.graphics,
                RectF {
                    x: left,
                    y: if minimal {
                        y + 2.0 * scale
                    } else {
                        y + 18.0 * scale
                    },
                    width: inner_w,
                    height: if minimal { 26.0 * scale } else { 30.0 * scale },
                },
                &snap.daily_7d,
                palette.accent,
                palette.accent_soft,
            );
        }

        if hovered && !cfg.locked && !cfg.click_through {
            let gx = pad + cw - 7.0 * scale;
            let gy = pad + ch - 7.0 * scale;
            let grip_color = if is_dark {
                argb(135, 255, 255, 255)
            } else {
                argb(120, 15, 23, 42)
            };
            draw_line(
                surface.graphics,
                gx - 5.0 * scale,
                gy + 1.0 * scale,
                gx + 1.0 * scale,
                gy - 5.0 * scale,
                1.2 * scale,
                grip_color,
            );
            draw_line(
                surface.graphics,
                gx - 1.0 * scale,
                gy + 1.0 * scale,
                gx + 1.0 * scale,
                gy - 1.0 * scale,
                1.2 * scale,
                grip_color,
            );
        }

        for font in [f_title, f_badge, f_kpi_lbl, f_kpi_val, f_row, f_row_b] {
            if !font.is_null() {
                GdipDeleteFont(font);
            }
        }

        surface.present(hwnd, pos, present_opacity);
    }
}

fn render_floating_compact(
    hwnd: Hwnd,
    frame: RenderFrame,
    cfg: &FloatingWidgetConfig,
    snap: &WidgetTelemetrySnapshot,
) {
    let RenderFrame {
        pos,
        width,
        height,
        scale,
        dpi_scale,
        is_dark,
        hovered,
        pulse_phase,
    } = frame;
    unsafe {
        let Some(surface) = SurfaceGuard::acquire(SurfaceSlot::Floating, width, height) else {
            return;
        };
        let palette = Palette::for_theme_with_accent(is_dark, false, false, cfg.accent);
        let segments: Vec<_> = build_pill_segments(&cfg.metrics, snap, &palette)
            .into_iter()
            .take(4)
            .collect();
        GdipGraphicsClear(surface.graphics, 0);

        let (bg_alpha, present_opacity) = blur_opacity_split(cfg.backdrop, cfg.opacity);
        let w = width as f32;
        let h = height as f32;
        let r = if cfg.backdrop.is_enabled() {
            backdrop_corner_radius_px(cfg.corner_radius, dpi_scale).min(h * 0.49)
        } else {
            (cfg.corner_radius as f32 * scale).min(h * 0.49)
        };
        fill_round_rect(
            surface.graphics,
            if cfg.blur_background { 0.0 } else { 1.0 },
            if cfg.blur_background { 0.0 } else { 1.0 },
            if cfg.blur_background { w } else { w - 2.0 },
            if cfg.blur_background { h } else { h - 2.0 },
            r,
            backdrop_bg_color(palette.bg, cfg.backdrop, is_dark, bg_alpha),
        );
        if cfg.show_border || hovered {
            let inset = if cfg.blur_background { 0.5 } else { 1.0 };
            stroke_round_rect(
                surface.graphics,
                RectF {
                    x: inset,
                    y: inset,
                    width: w - inset * 2.0,
                    height: h - inset * 2.0,
                },
                r,
                if hovered { 1.25 * scale } else { 1.0 * scale },
                if hovered {
                    palette.border_hover
                } else {
                    palette.border
                },
            );
        }

        let font_val = surface.make_font(12.5 * scale, true);
        let font_lbl = surface.make_font(10.0 * scale, false);
        let mut content_w = 0.0_f32;
        for (i, seg) in segments.iter().enumerate() {
            if i > 0 {
                content_w += 16.0 * scale;
            }
            if seg.dot_color.is_some() {
                content_w += 8.5 * scale;
            }
            if !seg.label.is_empty() {
                content_w += surface.measure_text(&seg.label, font_lbl) + 3.0 * scale;
            }
            content_w += surface.measure_text(&seg.value, font_val);
        }
        let divider_color = if is_dark {
            argb(52, 255, 255, 255)
        } else {
            argb(56, 15, 23, 42)
        };
        let mut x = ((w - content_w) * 0.5).max(12.0 * scale);
        let cy = h * 0.5;
        for (i, seg) in segments.iter().enumerate() {
            if i > 0 {
                draw_line(
                    surface.graphics,
                    x + 8.0 * scale,
                    h * 0.30,
                    x + 8.0 * scale,
                    h * 0.70,
                    1.0,
                    divider_color,
                );
                x += 16.0 * scale;
            }
            if let Some(dot) = seg.dot_color {
                let dr = if dot == palette.live && pulse_phase {
                    3.1 * scale
                } else {
                    2.5 * scale
                };
                fill_circle(surface.graphics, x + 2.8 * scale, cy, dr, dot);
                x += 8.5 * scale;
            }
            if !seg.label.is_empty() {
                let lw = surface.measure_text(&seg.label, font_lbl);
                surface.draw_text(
                    &seg.label,
                    font_lbl,
                    RectF {
                        x,
                        y: 0.5 * scale,
                        width: lw + 2.0 * scale,
                        height: h,
                    },
                    surface.fmt_left,
                    palette.text_muted,
                );
                x += lw + 3.0 * scale;
            }
            let vw = surface.measure_text(&seg.value, font_val);
            surface.draw_text(
                &seg.value,
                font_val,
                RectF {
                    x,
                    y: 0.0,
                    width: vw + 2.0 * scale,
                    height: h,
                },
                surface.fmt_left,
                seg.value_color,
            );
            x += vw;
        }
        if !font_val.is_null() {
            GdipDeleteFont(font_val);
        }
        if !font_lbl.is_null() {
            GdipDeleteFont(font_lbl);
        }
        surface.present(hwnd, pos, present_opacity);
    }
}

unsafe fn draw_progress_bar(g: *mut c_void, rect: RectF, ratio: f32, track: u32, fill: u32) {
    let r = rect.height * 0.5;
    fill_round_rect(g, rect.x, rect.y, rect.width, rect.height, r, track);
    let clamped = ratio.clamp(0.0, 1.0);
    let fw = (rect.width * clamped).max(if clamped > 0.0 { rect.height } else { 0.0 });
    if fw > 0.5 {
        fill_round_rect(g, rect.x, rect.y, fw, rect.height, r, fill);
    }
}

unsafe fn draw_sparkline(g: *mut c_void, rect: RectF, values: &[u64], stroke: u32, fill: u32) {
    if values.len() < 2 {
        return;
    }
    let max_val = (*values.iter().max().unwrap_or(&1)).max(1) as f32;
    let step_x = rect.width / (values.len() - 1) as f32;
    let pad_y = 2.0;
    let usable_h = (rect.height - pad_y * 2.0).max(4.0);

    let pts: Vec<PointF> = values
        .iter()
        .enumerate()
        .map(|(i, &v)| PointF {
            x: rect.x + i as f32 * step_x,
            y: rect.y + pad_y + usable_h * (1.0 - (v as f32 / max_val)),
        })
        .collect();

    let mut area: *mut c_void = ptr::null_mut();
    if GdipCreatePath(FILL_MODE_ALTERNATE, &mut area) == 0 && !area.is_null() {
        GdipAddPathLine(area, pts[0].x, rect.y + rect.height, pts[0].x, pts[0].y);
        for pair in pts.windows(2) {
            GdipAddPathLine(area, pair[0].x, pair[0].y, pair[1].x, pair[1].y);
        }
        let last = pts[pts.len() - 1];
        GdipAddPathLine(area, last.x, last.y, last.x, rect.y + rect.height);
        GdipClosePathFigure(area);
        let mut brush: *mut c_void = ptr::null_mut();
        if GdipCreateSolidFill(fill, &mut brush) == 0 && !brush.is_null() {
            GdipFillPath(g, brush, area);
            GdipDeleteBrush(brush);
        }
        GdipDeletePath(area);
    }

    let mut line: *mut c_void = ptr::null_mut();
    if GdipCreatePath(FILL_MODE_ALTERNATE, &mut line) == 0 && !line.is_null() {
        for pair in pts.windows(2) {
            GdipAddPathLine(line, pair[0].x, pair[0].y, pair[1].x, pair[1].y);
        }
        let mut pen: *mut c_void = ptr::null_mut();
        if GdipCreatePen1(stroke, 1.6, UNIT_PIXEL, &mut pen) == 0 && !pen.is_null() {
            GdipSetPenStartCap(pen, LINE_CAP_ROUND);
            GdipSetPenEndCap(pen, LINE_CAP_ROUND);
            GdipSetPenLineJoin(pen, LINE_JOIN_ROUND);
            GdipDrawPath(g, pen, line);
            GdipDeletePen(pen);
        }
        GdipDeletePath(line);
    }

    if let Some(last) = pts.last() {
        fill_circle(g, last.x, last.y, 2.6, stroke);
    }
}
