use super::analysis::model;
use super::jobs::{receive, spawn, Job};
use super::RuntimeState;
use crate::data::DataMode;
use crate::format::format_tool_label;
use crate::session_history::{self as source, Edit, History, Message, PAGE_SIZE};
use crate::{Analysis, AppWindow, ConversationLine, HistoryUi, Navigation, Page};
use slint::{ComponentHandle, SharedString};
use std::{cell::RefCell, collections::BTreeMap, rc::Rc};

#[derive(Clone)]
pub(super) struct Target {
    pub tool: String,
    pub id: String,
    pub generating: bool,
}

#[derive(Default)]
pub(super) struct Dialog {
    sample: BTreeMap<String, Option<Vec<Message>>>,
    target: Option<Target>,
    history: Option<History>,
    offset: usize,
    job: Job<Reply>,
}

enum Reply {
    Page(History, usize, bool),
    Removed(String),
    Deleted(usize),
}

fn last_offset(total: usize) -> usize {
    total.saturating_sub(1) / PAGE_SIZE * PAGE_SIZE
}

fn read(target: Target, part: Option<usize>, offset: Option<usize>) -> Result<Reply, String> {
    let mut block = source::get_session_history(
        target.tool.clone(),
        target.id.clone(),
        part,
        offset.unwrap_or_default(),
    )?;
    let resolved = offset.unwrap_or(usize::MAX).min(last_offset(block.total));
    if resolved != offset.unwrap_or_default() {
        block =
            source::get_session_history(target.tool, target.id, Some(block.part_index), resolved)?;
    }
    Ok(Reply::Page(block, resolved, offset.is_none()))
}

fn sample(title: &str) -> Vec<Message> {
    [
        title,
        "已读取示例项目中的记录，下面按日期汇总用量。",
        "也列出缓存和输出各自的占比。",
        "已按模型分组，并把未计价的记录单独列出。",
    ]
    .iter()
    .enumerate()
    .map(|(index, text)| Message {
        line: index * 2 + 1,
        pointer: format!("/content/{index}"),
        role: if index % 2 == 0 { "user" } else { "assistant" },
        text: (*text).to_owned(),
    })
    .collect()
}

fn cancel(ui: &HistoryUi<'_>) {
    ui.set_selected(-1);
    ui.set_operation(Default::default());
    ui.set_draft(Default::default());
    ui.set_error(Default::default());
}

fn clear(ui: &HistoryUi<'_>) {
    cancel(ui);
    ui.set_message(Default::default());
    ui.set_lines(Default::default());
    ui.set_parts(0);
    ui.set_part(0);
    ui.set_page(0);
    ui.set_pages(0);
    ui.set_jump(Default::default());
    ui.set_total(0);
    ui.set_writable(false);
    ui.set_generating(false);
    ui.set_busy(false);
    ui.set_saving(false);
}

impl Dialog {
    pub(super) fn close(&mut self, window: &AppWindow) {
        let ui = window.global::<HistoryUi>();
        self.job = None;
        self.history = None;
        self.target = None;
        self.offset = 0;
        ui.set_open(false);
        ui.set_tool(Default::default());
        ui.set_name(Default::default());
        clear(&ui);
    }

    fn begin(
        &mut self,
        ui: &HistoryUi<'_>,
        saving: bool,
        job: impl FnOnce() -> Result<Reply, String> + Send + 'static,
    ) -> Result<(), String> {
        self.job = Some(spawn(job)?);
        ui.set_busy(true);
        ui.set_saving(saving);
        ui.set_message(Default::default());
        Ok(())
    }

    fn load(
        &mut self,
        ui: &HistoryUi<'_>,
        part: Option<usize>,
        offset: Option<usize>,
    ) -> Result<(), String> {
        let target = self.target.clone().ok_or("未选择会话")?;
        if ui.get_demo() {
            let messages = self
                .sample
                .entry(target.id.clone())
                .or_insert_with(|| Some(sample(&ui.get_name())))
                .as_ref()
                .ok_or("样例源文件已移除")?;
            let block = History {
                revision: String::new(),
                messages: messages.clone(),
                total: messages.len(),
                writable: !matches!(target.tool.as_str(), "antigravity" | "pi"),
                part_index: 0,
                part_count: 1,
            };
            self.render(ui, block, 0, offset.is_none());
            return Ok(());
        }
        self.begin(ui, false, move || read(target, part, offset))
    }

    fn render(&mut self, ui: &HistoryUi<'_>, block: History, offset: usize, bottom: bool) {
        let edited = ui.get_saving();
        clear(ui);
        if edited {
            ui.set_message("已保存，原文件已备份至同目录 .bak 文件".into());
        }
        let generating = self.target.as_ref().is_some_and(|item| item.generating);
        ui.set_generating(generating);
        ui.set_writable(block.writable && !generating);
        ui.set_part((block.part_index + 1) as i32);
        ui.set_parts(block.part_count as i32);
        ui.set_total(block.total as i32);
        ui.set_pages(block.total.div_ceil(PAGE_SIZE).max(1) as i32);
        self.offset = offset.min(last_offset(block.total));
        let page = (self.offset / PAGE_SIZE + 1) as i32;
        ui.set_page(page);
        ui.set_jump(page.to_string().into());
        ui.set_lines(model(
            block
                .messages
                .iter()
                .map(|item| ConversationLine {
                    role: if item.role == "user" {
                        "用户"
                    } else {
                        "助手"
                    }
                    .into(),
                    line: format!("行 #{}", item.line).into(),
                    text: item.text.as_str().into(),
                })
                .collect(),
        ));
        ui.set_bottom(bottom);
        ui.set_revision(ui.get_revision().wrapping_add(1));
        self.history = Some(block);
    }

    fn command(&mut self, ui: &HistoryUi<'_>, action: &str, value: i32) -> Result<(), String> {
        let target = self.target.clone().ok_or("请先选择会话")?;
        let block = self.history.as_ref().ok_or("未读取到会话正文")?;
        let op = ui.get_operation();
        if op.is_empty() {
            match action {
                "part" if (1..=ui.get_parts()).contains(&value) => {
                    return self.load(ui, Some((value - 1) as usize), None)
                }
                "page" | "jump" => {
                    let page = if action == "jump" {
                        ui.get_jump().trim().parse().unwrap_or(0)
                    } else {
                        value
                    };
                    if !(1..=ui.get_pages()).contains(&page) {
                        ui.set_jump(ui.get_page().to_string().into());
                        return Err("页码不在可用范围内".into());
                    }
                    return self.load(
                        ui,
                        Some(block.part_index),
                        Some((page - 1) as usize * PAGE_SIZE),
                    );
                }
                _ => {}
            }
        }
        if target.generating || !block.writable || !ui.get_writable() {
            return Err("当前会话为只读".into());
        }
        let revision = block.revision.clone();
        if action == "remove" && op.is_empty() && block.part_count == 1 {
            ui.set_operation("remove".into());
            return Ok(());
        }
        if action == "remove-file" && op == "remove" && block.part_count == 1 {
            if ui.get_demo() {
                self.sample.insert(target.id, None);
                self.history = None;
                clear(ui);
                ui.set_message("已移除当前窗口中的样例会话正文".into());
                return Ok(());
            }
            return self.begin(ui, true, move || {
                source::remove_source_session(target.tool, target.id, revision).map(Reply::Removed)
            });
        }
        let index = usize::try_from(value).map_err(|_| "请选择一段正文")?;
        let item = block.messages.get(index).ok_or("正文已变化，请重新读取")?;
        if matches!(action, "edit" | "confirm") && op.is_empty() {
            ui.set_selected(value);
            ui.set_operation(SharedString::from(action));
            if action == "edit" {
                ui.set_draft(item.text.as_str().into());
            }
            return Ok(());
        }
        if ui.get_selected() != value
            || !matches!(
                (action, op.as_str()),
                ("save", "edit") | ("delete", "confirm")
            )
        {
            return Err("请先选择编辑或确认删除".into());
        }
        let text = (action == "save").then(|| ui.get_draft().to_string());
        if text
            .as_ref()
            .is_some_and(|body| body.trim().is_empty() || body.len() > source::MAX_TEXT)
        {
            return Err("正文不能为空且不能超过 256 KiB".into());
        }
        if ui.get_demo() {
            let sample = self
                .sample
                .get_mut(&target.id)
                .and_then(Option::as_mut)
                .ok_or("样例不存在")?;
            if let Some(text) = text {
                sample[index].text = text;
            } else {
                sample.remove(index);
            }
            self.load(ui, None, Some(0))?;
            ui.set_message("样例已更新".into());
            return Ok(());
        }
        let edit = Edit {
            line: item.line,
            pointer: item.pointer.clone(),
            delete: text.is_none(),
            text,
        };
        let part = block.part_index;
        let offset = self.offset;
        self.begin(ui, true, move || {
            source::save_session_message(target.tool, target.id, revision, edit, Some(part), offset)
                .map(|block| Reply::Page(block, offset, false))
        })
    }
}

pub(super) fn install(window: &AppWindow, state: &Rc<RefCell<RuntimeState>>) {
    let weak = window.as_weak();
    let shared = state.clone();
    window
        .global::<HistoryUi>()
        .on_command(move |action, value| {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let mut state = shared.borrow_mut();
            if let Err(error) = state.history_action(&window, &action, value) {
                let ui = window.global::<HistoryUi>();
                if ui.get_open() {
                    ui.set_error(error.into());
                } else {
                    state.show_toast(&window, &error, 2);
                }
            }
        });
}

impl RuntimeState {
    fn history_action(
        &mut self,
        window: &AppWindow,
        action: &str,
        value: i32,
    ) -> Result<(), String> {
        let ui = window.global::<HistoryUi>();
        if self.preferences.display.privacy
            || window.global::<Navigation>().get_current().id != Page::Sessions
            || matches!(self.mode, DataMode::ReadOnly(_))
        {
            self.history.close(window);
            return Err("当前模式不可访问会话正文".into());
        }
        if ui.get_saving() {
            return Ok(());
        }
        if action == "close"
            || (action == "escape" && ui.get_operation().is_empty())
            || (matches!(action, "cancel" | "escape") && ui.get_operation() == "usage")
        {
            self.history.close(window);
            return Ok(());
        }
        if ui.get_busy() {
            return Ok(());
        }
        ui.set_error(Default::default());
        ui.set_message(Default::default());
        if matches!(action, "open" | "usage") && !ui.get_open() {
            let analysis = window.global::<Analysis>();
            if !analysis.get_details() {
                return Err("请打开会话详情".into());
            }
            let target = self
                .analysis
                .session_targets
                .get(analysis.get_detail_key().as_str())
                .cloned()
                .ok_or("会话已更新，请重新打开")?;
            if action == "usage" && (target.generating || !matches!(self.mode, DataMode::Live(_))) {
                return Err("仅支持删除本机已结束会话的用量".into());
            }
            clear(&ui);
            ui.set_tool(format_tool_label(&target.tool).into());
            ui.set_name(analysis.get_detail_name());
            ui.set_generating(target.generating);
            self.history.target = Some(target);
            ui.set_open(true);
            analysis.set_details(false);
            if action == "usage" {
                ui.set_operation("usage".into());
                return Ok(());
            }
            return self.history.load(&ui, None, None);
        }
        if !ui.get_open() {
            return Ok(());
        }
        if matches!(action, "cancel" | "escape") {
            cancel(&ui);
            return Ok(());
        }
        if let Some(target) = self.history.target.as_mut() {
            if let Some(latest) = self.analysis.session_targets.get(&target.id) {
                target.generating = latest.generating;
            }
        }
        if action == "delete-usage" && ui.get_operation() == "usage" {
            let DataMode::Live(database) = self.mode.clone() else {
                return Err("请先连接本机".into());
            };
            let target = self.history.target.clone().ok_or("未选择会话")?;
            if target.generating {
                return Err("会话正在生成，不能删除".into());
            }
            return self.history.begin(&ui, true, move || {
                crate::agent::delete_usage(&database, &target.tool, &target.id).map(Reply::Deleted)
            });
        }
        self.history.command(&ui, action, value)
    }

    pub(super) fn poll_history(&mut self, window: &AppWindow) {
        let Some(result) = receive(&mut self.history.job) else {
            return;
        };
        let ui = window.global::<HistoryUi>();
        match result {
            Ok(Reply::Page(block, offset, bottom)) => {
                self.history.render(&ui, block, offset, bottom)
            }
            Ok(Reply::Removed(path)) => {
                self.history.history = None;
                clear(&ui);
                ui.set_message(format!("原会话文件已备份至 {path}").into());
            }
            Ok(Reply::Deleted(count)) => {
                self.history.close(window);
                self.show_toast(window, &format!("已删除 {count} 条用量记录"), 0);
                self.refresh(window);
            }
            Err(error) => {
                ui.set_busy(false);
                ui.set_saving(false);
                ui.set_error(error.into());
            }
        }
    }
}
