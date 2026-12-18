use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::{fs, io::Write, path::PathBuf};
use tauri::{AppHandle, Manager};

const CONFIG_FILE: &str = "subscriptions-config.json";
const ALLOWED_TOOLS: &[&str] = &["codex", "claude", "antigravity", "deepseek-harness", "pi"];

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SubscriptionPlan {
    pub id: String,
    pub tool_id: Option<String>,
    pub plan_name: String,
    pub monthly_price_microusd: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub billing_day: Option<u8>,
    pub enabled: bool,
}

fn valid_text(value: &str) -> bool {
    (1..=64).contains(&value.chars().count()) && !value.chars().any(char::is_control)
}

pub(crate) fn validate_plans(plans: &[SubscriptionPlan]) -> Result<(), String> {
    let mut ids = std::collections::HashSet::new();
    for plan in plans {
        if !valid_text(&plan.id)
            || !valid_text(&plan.plan_name)
            || plan.monthly_price_microusd < 0
            || plan.billing_day.is_some_and(|day| !(1..=31).contains(&day))
            || !ids.insert(&plan.id)
            || plan
                .tool_id
                .as_deref()
                .is_some_and(|tool| !ALLOWED_TOOLS.contains(&tool))
        {
            return Err("订阅方案内容无效".into());
        }
    }
    Ok(())
}

fn config_dir(app: &AppHandle) -> Result<PathBuf, String> {
    app.path()
        .app_local_data_dir()
        .map_err(|error| format!("无法获取应用本地数据目录：{error}"))
}

fn read_json<T: DeserializeOwned + Default>(app: &AppHandle) -> Result<T, String> {
    match fs::read(config_dir(app)?.join(CONFIG_FILE)) {
        Ok(bytes) => {
            serde_json::from_slice(&bytes).map_err(|error| format!("订阅配置格式无效：{error}"))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(T::default()),
        Err(error) => Err(format!("读取订阅配置失败：{error}")),
    }
}

fn write_json<T: Serialize>(app: &AppHandle, value: &T) -> Result<(), String> {
    let dir = config_dir(app)?;
    fs::create_dir_all(&dir).map_err(|error| format!("创建本地配置目录失败：{error}"))?;
    let bytes =
        serde_json::to_vec_pretty(value).map_err(|error| format!("编码订阅配置失败：{error}"))?;
    let mut temp = tempfile::NamedTempFile::new_in(&dir)
        .map_err(|error| format!("创建配置临时文件失败：{error}"))?;
    temp.write_all(&bytes)
        .and_then(|_| temp.as_file().sync_all())
        .map_err(|error| format!("写入订阅配置失败：{error}"))?;
    temp.persist(dir.join(CONFIG_FILE))
        .map_err(|error| format!("原子替换订阅配置失败：{}", error.error))?;
    Ok(())
}

#[tauri::command]
pub(crate) fn get_subscription_plans(app: AppHandle) -> Result<Vec<SubscriptionPlan>, String> {
    read_json(&app)
}

#[tauri::command]
pub(crate) fn save_subscription_plans(
    app: AppHandle,
    plans: Vec<SubscriptionPlan>,
) -> Result<Vec<SubscriptionPlan>, String> {
    validate_plans(&plans)?;
    write_json(&app, &plans)?;
    Ok(plans)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subscription_plan_validation_checks_ids_content_and_price() {
        let valid = SubscriptionPlan {
            id: "claude-pro".into(),
            tool_id: Some("claude".into()),
            plan_name: "Pro".into(),
            monthly_price_microusd: 20_000_000,
            billing_day: Some(15),
            enabled: true,
        };
        assert!(validate_plans(std::slice::from_ref(&valid)).is_ok());
        let mut invalid = valid.clone();
        invalid.billing_day = Some(32);
        assert!(validate_plans(&[invalid]).is_err());
        let mut invalid = valid.clone();
        invalid.monthly_price_microusd = -1;
        assert!(validate_plans(&[invalid]).is_err());
        let mut invalid = valid;
        invalid.plan_name = "".into();
        assert!(validate_plans(&[invalid]).is_err());
    }
}
