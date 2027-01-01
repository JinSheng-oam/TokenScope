use std::fmt::Write as _;
use std::sync::{Arc, OnceLock};

use chrono::NaiveDate;
use resvg::{tiny_skia, usvg};

use crate::format::{format_compact_tokens, format_number};
use crate::view_model::OverviewViewModel;

#[derive(Clone, Debug)]
pub struct Design {
    pub title: String,
    pub author: String,
    pub theme: i32,
    pub layout: i32,
    pub trend: i32,
    pub top: usize,
    pub flags: [bool; 9],
    pub heat_color: String,
    pub demo: bool,
}

pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl Picture {
    pub fn png(&self) -> Result<Vec<u8>, String> {
        let mut bytes = Vec::new();
        let mut encoder = png::Encoder::new(&mut bytes, self.width, self.height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().map_err(|error| error.to_string())?;
        writer
            .write_image_data(&self.rgba)
            .map_err(|error| error.to_string())?;
        writer.finish().map_err(|error| error.to_string())?;
        Ok(bytes)
    }

    #[cfg(any(windows, test))]
    fn dib(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(40 + self.rgba.len());
        for number in [
            40,
            self.width,
            self.height,
            0x0020_0001,
            0,
            self.rgba.len() as u32,
            0,
            0,
            0,
            0,
        ] {
            bytes.extend_from_slice(&number.to_le_bytes());
        }
        for row in self.rgba.chunks_exact(self.width as usize * 4).rev() {
            for pixel in row.chunks_exact(4) {
                bytes.extend_from_slice(&[pixel[2], pixel[1], pixel[0], 255]);
            }
        }
        bytes
    }

    #[cfg(windows)]
    pub fn copy(&self) -> Result<String, String> {
        use clipboard_win::{
            formats::{RawData, CF_DIB},
            set_clipboard,
        };
        set_clipboard(RawData(CF_DIB), self.dib()).map_err(|_| "无法写入图片剪贴板".to_string())?;
        Ok("已复制高清图片".to_owned())
    }
}

struct Palette {
    background: &'static str,
    panel: &'static str,
    chip: &'static str,
    line: &'static str,
    main: &'static str,
    secondary: &'static str,
    accent: &'static str,
    green: &'static str,
}

impl Palette {
    fn new(theme: i32) -> Self {
        let [background, panel, chip, line, main, secondary, accent, green] = match theme {
            1 => [
                "#f4f6fa", "#ffffff", "#f8fafc", "#e2e8f0", "#0f172a", "#526071", "#4f5bd5",
                "#059669",
            ],
            2 => [
                "#07111b", "#0f1d2b", "#122a36", "#234353", "#f0fdf9", "#9bbec9", "#34d399",
                "#22d3ee",
            ],
            3 => [
                "#15100d", "#201914", "#2e231c", "#443228", "#fff8ed", "#c5ae99", "#f7ad31",
                "#fb8263",
            ],
            _ => [
                "#0b0d14", "#151922", "#1c212b", "#292f3b", "#f1f5fb", "#93a1b6", "#9da6ff",
                "#32ce9d",
            ],
        };
        Self {
            background,
            panel,
            chip,
            line,
            main,
            secondary,
            accent,
            green,
        }
    }
}

fn escaped(text: &str, units: usize) -> String {
    let mut width = 0;
    let mut result = String::new();
    for character in text.chars().filter(|character| !character.is_control()) {
        width += if character.is_ascii() { 1 } else { 2 };
        if width > units {
            result.push('…');
            break;
        }
        match character {
            '<' => result.push_str("&lt;"),
            '>' => result.push_str("&gt;"),
            '&' => result.push_str("&amp;"),
            _ => result.push(character),
        }
    }
    result
}

#[derive(Default)]
struct Activity {
    active: u64,
    longest: u64,
    total: u128,
    peak: u64,
    peak_day: String,
}

impl Activity {
    fn measure(view: &OverviewViewModel) -> Self {
        let mut stats = Self::default();
        let mut previous: Option<NaiveDate> = None;
        let mut streak = 0;
        for day in view
            .trend
            .curve
            .points
            .iter()
            .filter(|day| day.total_tokens > 0)
        {
            let date = NaiveDate::parse_from_str(&day.date, "%Y-%m-%d").ok();
            streak = if date.is_some() && previous.and_then(|value| value.succ_opt()) == date {
                streak + 1
            } else {
                1
            };
            previous = date;
            stats.longest = stats.longest.max(streak);
            stats.total += u128::from(day.total_tokens);
            stats.active += 1;
            if day.total_tokens >= stats.peak {
                stats.peak = day.total_tokens;
                stats.peak_day.clone_from(&day.date);
            }
        }
        stats
    }
}

struct Canvas {
    content: String,
    colors: Palette,
    width: i32,
}

impl Canvas {
    fn rect(&mut self, left: i32, top: i32, width: i32, height: i32, radius: i32, fill: &str) {
        if width <= 0 || height <= 0 {
            return;
        }
        let _ = write!(
            self.content,
            r#"<rect x="{left}" y="{top}" width="{width}" height="{height}" rx="{radius}" fill="{fill}"/>"#
        );
    }

    fn panel(&mut self, left: i32, top: i32, width: i32, height: i32) {
        self.rect(left, top, width, height, 16, self.colors.line);
        self.rect(
            left + 1,
            top + 1,
            width - 2,
            height - 2,
            15,
            self.colors.panel,
        );
    }

    fn text(
        &mut self,
        origin: (i32, i32),
        size: i32,
        weight: u16,
        color: &str,
        text: &str,
        align: &str,
    ) {
        let (left, top) = origin;
        let label = escaped(text, 128);
        let _ = write!(
            self.content,
            r#"<text x="{left}" y="{top}" font-size="{size}" font-weight="{weight}" fill="{color}" text-anchor="{align}">{label}</text>"#
        );
    }

    fn label(&mut self, left: i32, top: i32, label: &str) {
        self.text((left, top), 11, 400, self.colors.secondary, label, "start");
    }

    fn value(&mut self, left: i32, top: i32, value: &str) {
        self.text((left, top), 14, 700, self.colors.main, value, "start");
    }

    fn right(&mut self, left: i32, top: i32, value: &str) {
        self.text((left, top), 11, 500, self.colors.secondary, value, "end");
    }

    fn header(&mut self, view: &OverviewViewModel, config: &Design, activity: &Activity) -> i32 {
        let compact = config.layout == 2;
        self.rect(26, 20, 24, 24, 7, self.colors.accent);
        for (position, height) in [5, 9, 14].into_iter().enumerate() {
            self.rect(
                31 + position as i32 * 5,
                39 - height,
                3,
                height,
                1,
                self.colors.background,
            );
        }
        self.value(58, 37, "TokenScope");
        let range = format!("{}    ·    {}", view.device_label, view.range_label);
        self.right(self.width - 26, 37, &range);
        let heading = if config.title.trim().is_empty() {
            "我的 AI 编程战报"
        } else {
            config.title.trim()
        };
        self.text(
            (26, 73),
            if compact { 21 } else { 24 },
            700,
            self.colors.main,
            &truncate(heading, 40),
            "start",
        );
        if compact {
            return 90;
        }
        let badge = if view.metrics.cache_bar >= 0.85 {
            "上下文缓存大师"
        } else if activity.longest >= 30 {
            "持续创作达人"
        } else {
            "AI 编程记录"
        };
        self.rect(26, 88, 108, 24, 12, self.colors.line);
        self.text((80, 104), 12, 700, self.colors.accent, badge, "middle");
        let message = format!(
            "缓存命中率 {}    ·    精确记录 {}    ·    {} 个活跃日",
            view.metrics.cache_rate, view.metrics.exact_ratio, activity.active
        );
        self.label(145, 104, &message);
        if config.flags[1] {
            let peak = format!(
                "单日峰值 {}   {}      ·      最长连续 {} 天",
                format_compact_tokens(activity.peak),
                activity.peak_day,
                activity.longest
            );
            self.label(26, 137, &peak);
            if !config.flags[8] {
                self.right(
                    self.width - 26,
                    137,
                    &format!("缓存节省估算 {}", view.metrics.cache_savings),
                );
            }
            165
        } else {
            128
        }
    }

    fn hero(&mut self, view: &OverviewViewModel, config: &Design, top: i32) -> i32 {
        let metrics = &view.metrics;
        let width = self.width - 52;
        self.panel(26, top, width, 178);
        self.rect(46, top, width - 40, 3, 2, "url(#rail)");
        self.label(46, top + 26, "总 Token 消耗量");
        self.text(
            (46, top + 63),
            30,
            700,
            self.colors.main,
            &metrics.total_full,
            "start",
        );
        if !config.flags[8] {
            let label = format!("API 估算  {}", metrics.base_cost);
            self.text(
                (self.width - 46, top + 35),
                12,
                700,
                self.colors.accent,
                &label,
                "end",
            );
        }
        let available = width - 40;
        self.rect(46, top + 80, available, 9, 4, self.colors.line);
        let mut left = 46;
        for (fraction, tint) in [
            (metrics.input_bar, "#6366f1"),
            (metrics.output_bar, "#a855f7"),
            (metrics.cache_share_bar, "#10b981"),
        ] {
            let size = ((fraction * available as f32).round() as i32)
                .clamp(0, (46 + available - left).max(0));
            self.rect(left, top + 80, size, 9, 2, tint);
            left += size;
        }
        let tiles = [
            ("净输入", &metrics.input_compact, &metrics.input_share),
            ("生成输出", &metrics.output_compact, &metrics.output_share),
            ("缓存读写", &metrics.cache_compact, &metrics.cache_rate),
            if config.flags[8] {
                ("非缓存", &metrics.non_cache_compact, &metrics.exact_ratio)
            } else {
                ("缓存节省", &metrics.cache_savings, &metrics.exact_ratio)
            },
        ];
        let step = (available + 8) / 4;
        for (index, (label, value, note)) in tiles.into_iter().enumerate() {
            let left = 46 + index as i32 * step;
            self.rect(left, top + 101, step - 8, 61, 8, self.colors.chip);
            self.label(left + 10, top + 118, label);
            self.value(left + 10, top + 138, value);
            self.label(left + 10, top + 154, note);
        }
        top + 188
    }

    fn insights(&mut self, activity: &Activity, config: &Design, top: i32, all_tokens: u64) -> i32 {
        let main = config.flags[1];
        let comparison = config.flags[2] && all_tokens > 0;
        if !main && !comparison {
            return top;
        }
        let height = 24 + i32::from(main) * 56 + i32::from(comparison) * 39;
        self.panel(26, top, self.width - 52, height);
        let mut cursor = top + 12;
        if main {
            let step = (self.width - 72) / 4;
            let average = ((activity.total + u128::from(activity.active / 2))
                / u128::from(activity.active.max(1)))
            .min(u128::from(u64::MAX)) as u64;
            let tiles = [
                ("活跃天数", format!("{} 天", activity.active)),
                ("最长连续", format!("{} 天", activity.longest)),
                ("活跃日均", format_compact_tokens(average)),
                ("单日峰值", format_compact_tokens(activity.peak)),
            ];
            for (index, (label, value)) in tiles.iter().enumerate() {
                let left = 40 + index as i32 * step;
                self.rect(left, cursor, step - 7, 49, 8, self.colors.chip);
                self.label(left + 10, cursor + 18, label);
                self.value(left + 10, cursor + 38, value);
            }
            cursor += 56;
        }
        if comparison {
            let lines = all_tokens as f64 / 12.0;
            let books = all_tokens as f64 / 150_000.0;
            let volume = if lines >= 1e8 {
                format!("{:.1} 亿行", lines / 1e8)
            } else if lines >= 1e4 {
                format!("{:.1} 万行", lines / 1e4)
            } else {
                format!("{} 行", format_number(lines.round().max(1.0) as u64))
            };
            let books = if books < 10.0 {
                format!("{:.1}", books.max(0.1))
            } else {
                format_number(books.round() as u64)
            };
            self.rect(40, cursor, self.width - 80, 34, 8, self.colors.line);
            self.text(
                (52, cursor + 22),
                12,
                600,
                self.colors.accent,
                &format!("算力换算   约合 {volume}代码吞吐量 · 相当于精读 {books} 本书"),
                "start",
            );
        }
        top + height + 10
    }
}

fn truncate(value: &str, units: usize) -> String {
    let mut used = 0;
    let mut result = String::new();
    for character in value.chars() {
        used += if character.is_ascii() { 1 } else { 2 };
        if used > units {
            result.push('…');
            break;
        }
        result.push(character);
    }
    result
}

struct Ranking<'rows> {
    title: &'static str,
    rows: Vec<(&'rows str, &'rows str, &'rows str, f32)>,
}

impl Canvas {
    fn trend(&mut self, view: &OverviewViewModel, config: &Design, top: i32) -> i32 {
        if config.trend == 2 {
            return top;
        }
        let heatmap = &view.trend.heatmap;
        let curve = &view.trend.curve;
        let grid = config.trend == 0;
        let step = ((self.width - 132) / heatmap.week_count.max(1) as i32).clamp(7, 22);
        let height = if grid { 7 * step + 86 } else { 198 };
        self.panel(26, top, self.width - 52, height);
        self.value(
            44,
            top + 28,
            if grid {
                "活跃度热力图"
            } else {
                "Token 使用趋势"
            },
        );
        self.right(
            self.width - 44,
            top + 28,
            if grid {
                &heatmap.active_label
            } else {
                &curve.date_range_label
            },
        );
        if grid {
            let left = (self.width - step * heatmap.week_count as i32) / 2 + 10;
            for month in &heatmap.months {
                let position = left + step * month.col_index as i32;
                self.label(position.min(self.width - 72), top + 51, &month.label);
            }
            for (index, weekday) in ["一", "三", "五", "日"].iter().enumerate() {
                self.label(
                    left - 23,
                    top + 61 + step * index as i32 * 2 + step / 2,
                    weekday,
                );
            }
            for cell in heatmap.cells.iter().filter(|cell| cell.state_kind != 0) {
                let origin = left + step * cell.col_index as i32;
                let baseline = top + 58 + step * cell.row_index as i32;
                self.rect(origin, baseline, step - 3, step - 3, 3, self.colors.line);
                if cell.level > 0 && cell.state_kind == 3 {
                    let opacity = [0.0, 0.27, 0.51, 0.76, 1.0][cell.level.clamp(0, 4) as usize];
                    let _ = write!(self.content, r#"<g opacity="{opacity}">"#);
                    self.rect(origin, baseline, step - 3, step - 3, 3, &config.heat_color);
                    self.content.push_str("</g>");
                }
            }
            self.label(44, top + height - 12, &heatmap.peak_label);
            self.right(
                self.width - 44,
                top + height - 12,
                &format!("{} 周", heatmap.week_count),
            );
        } else if !curve.points.is_empty() {
            let left = 88;
            let chart_width = self.width - left - 46;
            for (index, label) in [&curve.axis_top_label, &curve.axis_mid_label, "0"]
                .iter()
                .enumerate()
            {
                let origin = top + 52 + index as i32 * 57;
                self.right(left - 8, origin + 4, label);
                self.rect(left, origin, chart_width, 1, 0, self.colors.line);
            }
            let mut points = String::new();
            let count = curve.points.len();
            let mut peak = (0u64, 0, 0);
            for (index, day) in curve.points.iter().enumerate() {
                let position = if count == 1 {
                    left + chart_width / 2
                } else {
                    left + chart_width * index as i32 / (count - 1) as i32
                };
                let height = top + 166
                    - (day.total_tokens as f64 / curve.axis_max.max(1) as f64 * 114.0)
                        .round()
                        .clamp(0.0, 114.0) as i32;
                if day.total_tokens >= peak.0 {
                    peak = (day.total_tokens, position, height);
                }
                let _ = write!(points, "{position},{height} ");
            }
            let color = self.colors.accent;
            let _ = write!(
                self.content,
                r#"<polyline points="{points}" stroke="{color}" fill="none" stroke-width="1.7" stroke-linejoin="round"/><circle cx="{}" cy="{}" r="3.5" fill="{color}"/>"#,
                peak.1, peak.2
            );
            self.label(44, top + height - 12, &curve.points[0].date);
            self.right(
                self.width - 44,
                top + height - 12,
                &curve.points[count - 1].date,
            );
        }
        top + height + 10
    }

    fn ranking(
        &mut self,
        rank: &Ranking<'_>,
        left: i32,
        top: i32,
        width: i32,
        limit: usize,
    ) -> i32 {
        let height = 48 + rank.rows.len().min(limit) as i32 * 37;
        self.panel(left, top, width, height);
        self.value(left + 18, top + 26, &format!("{} Top {limit}", rank.title));
        self.right(left + width - 18, top + 26, "按消耗总量排序");
        let colors = ["#818cf8", "#10b981", "#f59e0b", "#ec4899", "#06b6d4"];
        for (index, (name, value, share, fraction)) in rank.rows.iter().take(limit).enumerate() {
            let baseline = top + 51 + index as i32 * 37;
            self.rect(left + 19, baseline - 8, 7, 7, 4, colors[index]);
            self.text(
                (left + 33, baseline),
                12,
                600,
                self.colors.main,
                &truncate(name, ((width - 250) / 8).max(14) as usize),
                "start",
            );
            self.text(
                (left + width - 82, baseline),
                12,
                600,
                self.colors.main,
                value,
                "end",
            );
            self.right(left + width - 18, baseline, share);
            self.rect(left + 19, baseline + 9, width - 38, 5, 3, self.colors.line);
            self.rect(
                left + 19,
                baseline + 9,
                ((width - 38) as f32 * fraction.clamp(0.0, 1.0)).round() as i32,
                5,
                3,
                colors[index],
            );
        }
        top + height + 10
    }

    fn rankings(&mut self, view: &OverviewViewModel, config: &Design, top: i32) -> i32 {
        let mut groups = Vec::new();
        if config.flags[3] && !view.models.is_empty() {
            let max = view.models[0].share_fraction.max(f32::EPSILON);
            groups.push(Ranking {
                title: "主力模型",
                rows: view
                    .models
                    .iter()
                    .map(|row| {
                        (
                            row.name.as_str(),
                            row.total_compact.as_str(),
                            row.share_label.as_str(),
                            row.share_fraction / max,
                        )
                    })
                    .collect(),
            });
        }
        for (index, title, card) in [
            (4, "工具生态", &view.optional_cards.tools),
            (5, "热门项目", &view.optional_cards.projects),
            (6, "多设备分布", &view.optional_cards.devices),
        ] {
            if config.flags[index] && !card.rows.is_empty() {
                groups.push(Ranking {
                    title,
                    rows: card
                        .rows
                        .iter()
                        .map(|row| {
                            (
                                row.label.as_str(),
                                row.value.as_str(),
                                row.share.as_str(),
                                row.bar,
                            )
                        })
                        .collect(),
                });
            }
        }
        let mut cursor = top;
        let columns = if config.layout == 1 { 2 } else { 1 };
        let limit = if config.layout == 2 {
            3
        } else {
            config.top.clamp(3, 5)
        };
        for pair in groups.chunks(columns) {
            let width = if pair.len() > 1 {
                (self.width - 64) / 2
            } else {
                self.width - 52
            };
            let first = self.ranking(&pair[0], 26, cursor, width, limit);
            cursor = if let Some(second) = pair.get(1) {
                first.max(self.ranking(second, 38 + width, cursor, width, limit))
            } else {
                first
            };
        }
        cursor
    }

    fn finish(mut self, config: &Design, top: i32) -> String {
        self.label(
            28,
            top + 17,
            if config.demo {
                "TokenScope  ·  离线样例"
            } else {
                "TokenScope"
            },
        );
        self.right(self.width - 28, top + 17, &truncate(&config.author, 44));
        let height = top + 42;
        let width = self.width;
        let palette = &self.colors;
        let (background, accent, green) = (palette.background, palette.accent, palette.green);
        let content = self.content;
        format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}" viewBox="0 0 {width} {height}">
          <defs>
          <linearGradient id="rail"><stop stop-color="{accent}"/><stop offset="0.53" stop-color="#a366f0"/><stop offset="1" stop-color="{green}"/></linearGradient>
          <radialGradient id="glow" cx="0.1" cy="0.05" r="0.86"><stop stop-color="{accent}" stop-opacity="0.16"/><stop offset="1" stop-color="{background}" stop-opacity="0"/></radialGradient>
          <pattern id="dots" width="18" height="18" patternUnits="userSpaceOnUse"><circle cx="1" cy="1" r="0.85" fill="{accent}" opacity=".15"/></pattern>
          </defs><rect width="{width}" height="{height}" fill="{background}"/>
          <rect width="{width}" height="400" fill="url(#glow)"/><rect width="{width}" height="{height}" fill="url(#dots)"/>
          <g font-family="Segoe UI, Microsoft YaHei, PingFang SC, Noto Sans CJK SC, sans-serif">{content}</g></svg>"##
        )
    }
}

fn poster(view: &OverviewViewModel, config: &Design, total: u64) -> String {
    let mut canvas = Canvas {
        content: String::new(),
        colors: Palette::new(config.theme),
        width: match config.layout {
            1 => 1080,
            2 => 600,
            _ => 680,
        },
    };
    let activity = Activity::measure(view);
    let mut cursor = canvas.header(view, config, &activity);
    if config.flags[0] {
        cursor = canvas.hero(view, config, cursor);
    }
    cursor = canvas.insights(&activity, config, cursor, total);
    cursor = canvas.trend(view, config, cursor);
    cursor = canvas.rankings(view, config, cursor);
    canvas.finish(config, cursor)
}

fn fonts() -> Arc<fontdb::Database> {
    static CACHE: OnceLock<Arc<fontdb::Database>> = OnceLock::new();
    CACHE
        .get_or_init(|| {
            let mut fonts = fontdb::Database::new();
            #[cfg(windows)]
            {
                let root = std::env::var_os("WINDIR")
                    .map(std::path::PathBuf::from)
                    .unwrap_or_else(|| "C:/Windows".into())
                    .join("Fonts");
                for name in [
                    "msyh.ttc",
                    "msyhbd.ttc",
                    "segoeui.ttf",
                    "seguisb.ttf",
                    "segoeuib.ttf",
                ] {
                    let _ = fonts.load_font_file(root.join(name));
                }
                fonts.set_sans_serif_family("Microsoft YaHei");
            }
            if fonts.is_empty() {
                fonts.load_system_fonts();
            }
            Arc::new(fonts)
        })
        .clone()
}

pub struct Rendered {
    pub original: Picture,
    pub preview: Picture,
}

pub fn render(view: &OverviewViewModel, config: &Design, total: u64) -> Result<Rendered, String> {
    let svg = poster(view, config, total);
    let options = usvg::Options {
        fontdb: fonts(),
        ..usvg::Options::default()
    };
    let tree = usvg::Tree::from_str(&svg, &options).map_err(|_| "无法生成分享画布")?;
    let size = tree.size().to_int_size();
    let (width, height) = (size.width() * 2, size.height() * 2);
    if width > 2160 || height > 5000 {
        return Err("分享图超出尺寸上限".into());
    }
    let raster = |scale: f32| -> Result<Picture, String> {
        let width = (size.width() as f32 * scale).round() as u32;
        let height = (size.height() as f32 * scale).round() as u32;
        let mut pixmap = tiny_skia::Pixmap::new(width, height).ok_or("无法创建分享画布")?;
        resvg::render(
            &tree,
            tiny_skia::Transform::from_scale(scale, scale),
            &mut pixmap.as_mut(),
        );
        Ok(Picture {
            width,
            height,
            rgba: pixmap.take(),
        })
    };
    let preview_width = if config.layout == 1 { 774.0 } else { 560.0 };
    Ok(Rendered {
        original: raster(2.0)?,
        preview: raster(preview_width / size.width() as f32)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clipboard_is_bottom_up_and_bgra() {
        let image = Picture {
            width: 1,
            height: 2,
            rgba: vec![1, 2, 3, 255, 4, 5, 6, 255],
        };
        let data = image.dib();
        assert_eq!(&data[40..], &[6, 5, 4, 255, 3, 2, 1, 255]);
        assert_eq!(&image.png().unwrap()[..8], b"\x89PNG\r\n\x1a\n");
    }

    #[test]
    fn titles_cannot_inject_svg_markup() {
        assert_eq!(escaped("<image>&\u{0}", 128), "&lt;image&gt;&amp;");
    }
}
