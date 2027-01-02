use crate::agent_customizations::{
    self as files, CustomizationEntry as Entry, CustomizationId as Id,
};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
pub(crate) enum Action {
    List {
        provider: String,
    },
    Select(Id),
    Prepare {
        provider: String,
        root: String,
        name: String,
    },
    Save {
        id: Id,
        expected: Option<String>,
        content: String,
    },
    Reference {
        id: Id,
        expected: Option<String>,
        content: String,
        enabled: bool,
        target_main: Option<String>,
    },
    Rename {
        id: Id,
        expected: String,
        name: String,
    },
    Delete {
        id: Id,
        expected: String,
    },
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Item {
    pub id: Id,
    pub path: String,
    pub exists: bool,
    pub editable: bool,
    pub primary: bool,
    pub linked: bool,
}

impl From<Entry> for Item {
    fn from(item: Entry) -> Self {
        Self {
            id: item.id,
            path: item.path,
            exists: item.exists,
            editable: item.editable,
            primary: item.instruction_entry,
            linked: item.linked,
        }
    }
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub(crate) struct View {
    pub entries: Vec<Item>,
    pub roots: Vec<String>,
    pub entry_presets: Vec<String>,
    pub selected: Option<Item>,
    pub content: Option<String>,
    pub main: Option<String>,
    pub available_mains: Vec<String>,
    pub referenced: bool,
    pub notice: String,
}

fn list(provider: &str) -> Result<Vec<Entry>, String> {
    let mut items = files::list(provider)?;
    items.retain(|item| item.kind == "instruction");
    items.sort_by_key(|item| {
        (
            !item.instruction_entry,
            !item.exists,
            item.id.root.clone(),
            item.id.name.clone(),
        )
    });
    Ok(items)
}

fn primary<'a>(files: &'a [Entry], id: &Id) -> Option<&'a Entry> {
    files
        .iter()
        .filter(|item| item.instruction_entry && item.id.root == id.root)
        .min_by_key(|item| match (item.exists, item.id.name.as_str()) {
            (true, "AGENTS.override.md") => 0,
            (true, "AGENTS.md" | "CLAUDE.md") => 1,
            (true, _) => 2,
            (_, "AGENTS.md" | "CLAUDE.md") => 3,
            _ => 4,
        })
}

fn reference_line(line: &str, path: &str, name: &str) -> bool {
    let Some(value) = line.trim().strip_prefix('@') else {
        return false;
    };
    let mut reference = value.trim();
    if let Some((_, target)) = reference
        .strip_prefix('[')
        .and_then(|body| body.split_once("]("))
    {
        let Some(inner) = target.strip_suffix(')') else {
            return false;
        };
        reference = inner.trim();
    }
    for quote in ['"', '\''] {
        if let Some(value) = reference
            .strip_prefix(quote)
            .and_then(|part| part.strip_suffix(quote))
        {
            reference = value.trim();
            break;
        }
    }
    let reference = reference.replace('\\', "/");
    reference == path.replace('\\', "/")
        || reference == name
        || reference.strip_prefix("./") == Some(name)
}

fn endings(raw: Option<&str>, content: &str) -> String {
    let normalized = content.replace("\r\n", "\n");
    if raw.is_some_and(|text| text.contains("\r\n")) {
        normalized.replace('\n', "\r\n")
    } else {
        normalized
    }
}

fn update_ref(entry: &Entry, requested: bool, preferred_main: Option<&str>) -> Result<(), String> {
    if entry.instruction_entry || !entry.exists {
        return Err("只能引用已创建的辅助指令".into());
    }
    let entries = list(&entry.id.provider)?;
    let main = preferred_main
        .and_then(|name| {
            entries.iter().find(|item| {
                item.instruction_entry && item.id.root == entry.id.root && item.id.name == name
            })
        })
        .or_else(|| primary(&entries, &entry.id))
        .ok_or("当前目录没有入口文件")?;
    let previous = files::read(&main.id)?;
    let body = previous.as_deref().unwrap_or_default();
    let matches = |line: &str| reference_line(line, &entry.path, &entry.id.name);
    if body.lines().any(matches) == requested {
        return Ok(());
    }
    let content = if requested {
        let mut updated = body.trim_end().to_owned();
        if !updated.is_empty() {
            updated.push_str("\n\n");
        }
        updated.push('@');
        if entry.path.contains(' ') {
            updated.push('"');
        }
        updated.push_str(&entry.path);
        if entry.path.contains(' ') {
            updated.push('"');
        }
        updated.push('\n');
        updated
    } else {
        let joined = body
            .lines()
            .filter(|line| !matches(line))
            .collect::<Vec<_>>()
            .join("\n");
        if joined.trim_end().is_empty() {
            String::new()
        } else {
            format!("{}\n", joined.trim_end())
        }
    };
    let next = endings(previous.as_deref(), &content);
    files::save(&main.id, previous, next)
}

fn check(id: &Id, expected: &str) -> Result<(), String> {
    if !list(&id.provider)?.iter().any(|item| {
        item.id.root == id.root && item.id.name == id.name && item.editable && !item.linked
    }) {
        return Err("文件不可编辑或已移动".into());
    }
    if files::read(id)?.as_deref() != Some(expected) {
        return Err("指令文件已变化，请重新加载".into());
    }
    Ok(())
}

pub(crate) fn run(action: Action) -> Result<View, String> {
    let mut view = View::default();
    let mut prepare = None;
    let reference = match &action {
        Action::Reference {
            enabled,
            target_main,
            ..
        } => Some((*enabled, target_main.clone())),
        _ => None,
    };
    let (provider, selected) = match action {
        Action::List { provider } => (provider, None),
        Action::Select(id) => (id.provider.clone(), Some(id)),
        Action::Prepare {
            provider,
            root,
            name,
        } => {
            let item = files::prepare_instr(&provider, &root, &name)?;
            let id = item.id.clone();
            prepare = Some(item);
            (provider, Some(id))
        }
        Action::Save {
            id,
            expected,
            content,
        }
        | Action::Reference {
            id,
            expected,
            content,
            ..
        } => {
            if !files::roots(&id.provider)?
                .iter()
                .any(|root| root.kind == "instruction" && root.id == id.root)
            {
                return Err("不是受管理的指令目录".into());
            }
            let body = endings(expected.as_deref(), &content);
            if expected.as_deref() != Some(&body) {
                files::save(&id, expected, body)?;
            }
            if let Some((enabled, target_main)) = reference {
                let item = list(&id.provider)?
                    .into_iter()
                    .find(|item| item.id.root == id.root && item.id.name == id.name)
                    .ok_or("无法读取辅助指令")?;
                update_ref(&item, enabled, target_main.as_deref())?;
                view.notice = "已更新入口引用".into();
            } else {
                view.notice = "已保存到工具的本地文件".into();
            }
            (id.provider.clone(), Some(id))
        }
        Action::Rename { id, expected, name } => {
            check(&id, &expected)?;
            let renamed = files::rename_item(&id, &name)?;
            view.notice = "已重命名".into();
            (id.provider, Some(renamed.id))
        }
        Action::Delete { id, expected } => {
            check(&id, &expected)?;
            files::delete_instr(&id)?;
            view.notice = "已删除本地指令".into();
            (id.provider, None)
        }
    };
    let entries = list(&provider)?;
    let target = selected
        .as_ref()
        .and_then(|id| {
            entries
                .iter()
                .find(|entry| entry.id.root == id.root && entry.id.name == id.name)
        })
        .or(prepare.as_ref())
        .or_else(|| {
            if selected.is_none() {
                entries
                    .iter()
                    .find(|row| row.exists && row.editable)
                    .or(entries.first())
            } else {
                None
            }
        });
    if selected.is_some() && target.is_none() {
        return Err("指令文件已变化，请刷新列表".into());
    }
    if let Some(target) = target {
        view.selected = Some(target.clone().into());
        if target.exists && target.editable {
            view.content = files::read(&target.id)?;
        }
        if !target.instruction_entry {
            let mains: Vec<_> = entries
                .iter()
                .filter(|item| item.instruction_entry && item.id.root == target.id.root)
                .map(|item| item.id.name.clone())
                .collect();
            view.available_mains = mains;
            if let Some(main) = primary(&entries, &target.id) {
                view.main = Some(main.id.name.clone());
                view.referenced = files::read(&main.id)?.is_some_and(|raw| {
                    raw.lines()
                        .any(|line| reference_line(line, &target.path, &target.id.name))
                });
            }
        }
    }
    view.entry_presets = entries
        .iter()
        .filter(|entry| entry.instruction_entry && !entry.exists)
        .map(|entry| entry.id.name.clone())
        .collect();
    view.roots = files::roots(&provider)?
        .iter()
        .filter(|root| root.kind == "instruction")
        .map(|root| root.id.to_owned())
        .collect();
    view.entries = entries.into_iter().map(Into::into).collect();
    Ok(view)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn references_match_quoted_paths_relative_names_and_markdown_but_never_prose() {
        let path = r"C:\Tools Here\notes.md";
        for reference in [
            r#"@"C:/Tools Here/notes.md""#,
            "@./notes.md",
            r"@.\notes.md",
            "@notes.md",
            "@[指南](./notes.md)",
        ] {
            assert!(reference_line(reference, path, "notes.md"));
        }
        for other in [
            "text @notes.md",
            "@other/notes.md",
            "@notes.md extra",
            "@notes.md.bak",
        ] {
            assert!(!reference_line(other, path, "notes.md"));
        }
        assert_eq!(endings(Some("old\r\n"), "one\ntwo\r\n"), "one\r\ntwo\r\n");
    }
}
