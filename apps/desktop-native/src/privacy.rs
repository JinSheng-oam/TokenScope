use crate::projection::DeviceScope;
use crate::view_model::OverviewViewModel;

fn suffix(prefix: &str, key: &str) -> String {
    let code = format!("{prefix}:{}", key.trim())
        .encode_utf16()
        .fold(0x811c9dc5_u32, |hash, unit| {
            (hash ^ u32::from(unit)).wrapping_mul(0x01000193)
        });
    format!("{:04X}", code & 0xffff)
}

pub fn project(label: &str, key: &str) -> String {
    match (label.trim(), key.trim()) {
        ("未关联项目" | "no-project", _) | (_, "no-project") | ("", "") => {
            "未关联项目".to_owned()
        }
        ("全部项目", _) => "全部项目".to_owned(),
        (name, "") => format!("项目 #{}", suffix("project", name)),
        (_, id) => format!("项目 #{}", suffix("project", id)),
    }
}

pub fn device(id: &str) -> String {
    format!("设备 #{}", suffix("device", id))
}

pub fn session(id: &str) -> String {
    format!("会话 #{}", suffix("session", id))
}

pub fn masked_id(kind: &str, id: &str) -> String {
    format!("••••{}", suffix(kind, id))
}

pub fn redact(view: &mut OverviewViewModel, scope: &DeviceScope) {
    match scope {
        DeviceScope::All => {}
        DeviceScope::Local => view.device_label = "本机设备".to_owned(),
        DeviceScope::Remote(id) => view.device_label = device(id),
    }
    for option in &mut view.devices {
        if option.id == "local" {
            option.label = "本机设备".to_owned();
        } else if let Some(id) = option.id.strip_prefix("device:") {
            option.label = device(id);
            option.detail = masked_id("device-id", id);
        }
    }
    for row in &mut view.sessions {
        row.name = session(&row.session_id);
    }
    for row in &mut view.optional_cards.projects.rows {
        row.label = project(&row.label, &row.key);
    }
    for row in &mut view.optional_cards.devices.rows {
        row.label = if row.key == "local" {
            "本机设备".to_owned()
        } else {
            device(&row.key)
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aliases_are_stable_and_preserve_unassigned_projects() {
        assert_eq!(
            project("内部项目", "prj_123"),
            project("名称已变更", "prj_123")
        );
        assert_ne!(session("sess_123"), session("sess_456"));
        assert_eq!(project("no-project", "no-project"), "未关联项目");
        assert!(!device("测试主机").contains("测试主机"));
        assert_eq!(masked_id("device-id", "private").chars().count(), 8);
    }
}
