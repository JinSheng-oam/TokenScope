use std::cell::RefCell;
use std::rc::Rc;

use chrono::{Datelike, Duration, Local, NaiveDate};
use slint::{ComponentHandle, ModelRc, VecModel};

use super::RuntimeState;
use crate::data::parse_strict_iso_date;
use crate::{AppWindow, CalendarDay, CalendarUi};

#[derive(Default)]
pub(super) struct CalendarState {
    year: i32,
    month: u32,
    start: Option<NaiveDate>,
    end: Option<NaiveDate>,
    picking_end: bool,
}

impl CalendarState {
    fn ensure_init(&mut self, start_str: &str, end_str: &str) {
        let today = Local::now().date_naive();
        if let Ok(s) = parse_strict_iso_date(start_str.trim()) {
            self.start = Some(s);
        } else if self.start.is_none() {
            self.start = Some(today - Duration::days(6));
        }
        if let Ok(e) = parse_strict_iso_date(end_str.trim()) {
            self.end = Some(e);
        } else if self.end.is_none() {
            self.end = Some(today);
        }
        let anchor = self.end.or(self.start).unwrap_or(today);
        self.year = anchor.year();
        self.month = anchor.month();
        self.picking_end = false;
    }

    fn shift_month(&mut self, delta: i32) {
        let total = self.year * 12 + (self.month as i32 - 1) + delta;
        self.year = total.div_euclid(12);
        self.month = (total.rem_euclid(12) + 1) as u32;
    }

    fn render(&self, window: &AppWindow) {
        let ui = window.global::<CalendarUi>();
        let today = Local::now().date_naive();
        let Some(first) = NaiveDate::from_ymd_opt(self.year, self.month, 1) else {
            return;
        };
        let lead = first.weekday().num_days_from_monday() as i64;
        let grid_start = first - Duration::days(lead);
        let (range_lo, range_hi) = match (self.start, self.end) {
            (Some(a), Some(b)) if a <= b => (Some(a), Some(b)),
            (Some(a), Some(b)) => (Some(b), Some(a)),
            (Some(a), None) => (Some(a), Some(a)),
            (None, Some(b)) => (Some(b), Some(b)),
            (None, None) => (None, None),
        };
        let days: Vec<CalendarDay> = (0..42)
            .map(|i| {
                let d = grid_start + Duration::days(i);
                let in_month = d.year() == self.year && d.month() == self.month;
                let is_edge = range_lo == Some(d) || range_hi == Some(d);
                let in_range = match (range_lo, range_hi) {
                    (Some(lo), Some(hi)) => d >= lo && d <= hi,
                    _ => false,
                };
                CalendarDay {
                    day: d.day() as i32,
                    date: d.format("%Y-%m-%d").to_string().into(),
                    in_month,
                    in_range,
                    is_edge,
                    is_today: d == today,
                }
            })
            .collect();
        ui.set_month_label(format!("{} 年 {:02} 月", self.year, self.month).into());
        ui.set_days(ModelRc::new(VecModel::from(days)));
        ui.set_picking_end(self.picking_end);
        if let Some(s) = self.start {
            window.set_custom_start(s.format("%Y-%m-%d").to_string().into());
        }
        if let Some(e) = self.end {
            window.set_custom_end(e.format("%Y-%m-%d").to_string().into());
        }
    }
}

pub(super) fn install(window: &AppWindow, state: &Rc<RefCell<RuntimeState>>) {
    let ui = window.global::<CalendarUi>();
    let weak = window.as_weak();
    let shared = Rc::clone(state);
    ui.on_action(move |action, arg| {
        let Some(window) = weak.upgrade() else {
            return;
        };
        let mut st = shared.borrow_mut();
        match action.as_str() {
            "open" => {
                let s = window.get_custom_start().to_string();
                let e = window.get_custom_end().to_string();
                st.calendar.ensure_init(&s, &e);
                st.calendar.render(&window);
            }
            "prev" => {
                st.calendar.shift_month(-1);
                st.calendar.render(&window);
            }
            "next" => {
                st.calendar.shift_month(1);
                st.calendar.render(&window);
            }
            "pick" => {
                if let Ok(picked) = parse_strict_iso_date(arg.as_str()) {
                    if !st.calendar.picking_end {
                        st.calendar.start = Some(picked);
                        st.calendar.end = Some(picked);
                        st.calendar.picking_end = true;
                    } else {
                        let start = st.calendar.start.unwrap_or(picked);
                        let (lo, hi) = if picked < start {
                            (picked, start)
                        } else {
                            (start, picked)
                        };
                        let clamped_hi = (lo + Duration::days(92)).min(hi);
                        st.calendar.start = Some(lo);
                        st.calendar.end = Some(clamped_hi);
                        st.calendar.picking_end = false;
                    }
                    st.calendar.render(&window);
                }
            }
            "preset" => {
                let today = Local::now().date_naive();
                let (lo, hi) = match arg.as_str() {
                    "today" => (today, today),
                    "yesterday" => {
                        let y = today - Duration::days(1);
                        (y, y)
                    }
                    "7d" => (today - Duration::days(6), today),
                    "14d" => (today - Duration::days(13), today),
                    "30d" => (today - Duration::days(29), today),
                    "month" => {
                        let first = NaiveDate::from_ymd_opt(today.year(), today.month(), 1)
                            .unwrap_or(today);
                        (first, today)
                    }
                    "prev-month" => {
                        let this_first = NaiveDate::from_ymd_opt(today.year(), today.month(), 1)
                            .unwrap_or(today);
                        let prev_last = this_first - Duration::days(1);
                        let prev_first =
                            NaiveDate::from_ymd_opt(prev_last.year(), prev_last.month(), 1)
                                .unwrap_or(prev_last);
                        (prev_first, prev_last)
                    }
                    _ => return,
                };
                st.calendar.start = Some(lo);
                st.calendar.end = Some(hi);
                st.calendar.year = hi.year();
                st.calendar.month = hi.month();
                st.calendar.picking_end = false;
                st.calendar.render(&window);
            }
            _ => {}
        }
    });
}
