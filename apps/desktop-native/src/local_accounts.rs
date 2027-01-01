//! The original desktop stores subscription plans and budget rules separately.
//! Read these only for the explicitly connected local instance.
use serde_json::Value;
use std::fs;
use std::io::{self, Read, Write};
use std::path::Path;

use crate::finance::Config;

const BUDGETS: &str = "budget-alerts-config.json";
const PLANS: &str = "subscriptions-config.json";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Accounts {
    pub config: Config,
    pub day: u8,
}

fn document(path: &Path, empty: Value) -> Result<Value, String> {
    let file = match fs::File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(empty),
        Err(_) => return Err("无法读取本机预算或订阅配置".into()),
    };
    if crate::agent_customizations::is_link(path)
        || !file
            .metadata()
            .is_ok_and(|m| m.is_file() && m.len() <= 2 * 1024 * 1024)
    {
        return Err("本机配置不是常规文件或过大".into());
    }
    let mut data = Vec::new();
    file.take(2 * 1024 * 1024 + 1)
        .read_to_end(&mut data)
        .map_err(|_| "无法读取本机配置")?;
    serde_json::from_slice(&data).map_err(|_| "本机预算或订阅配置无效，未改动原文件".into())
}

fn parse(budgets: &Value, plans: &Value) -> Result<Accounts, String> {
    let day = match budgets.get("billingCycleDay") {
        Some(value) => value
            .as_u64()
            .filter(|day| (1..=31).contains(day))
            .ok_or("账单日无效")? as u8,
        None => 1,
    };
    if !budgets.is_object() || !plans.is_array() {
        return Err("本机预算或订阅配置格式不兼容".into());
    }
    let mut config: Config = serde_json::from_value(budgets.clone()).map_err(|_| "预算配置无效")?;
    config.plans = serde_json::from_value(plans.clone()).map_err(|_| "订阅配置无效")?;
    config.validate()?;
    Ok(Accounts { config, day })
}

fn documents(db: &Path) -> Result<(Value, Value), String> {
    Ok((
        document(&db.with_file_name(BUDGETS), serde_json::json!({}))?,
        document(&db.with_file_name(PLANS), serde_json::json!([]))?,
    ))
}

pub(crate) fn read(db: &Path) -> Result<Accounts, String> {
    let (budgets, plans) = documents(db)?;
    parse(&budgets, &plans)
}

fn merge_rows(old: &Value, new: &mut Value) {
    let (Some(old), Some(new)) = (old.as_array(), new.as_array_mut()) else {
        return;
    };
    for row in new {
        if let Some(mut original) = old
            .iter()
            .find(|item| item.get("id") == row.get("id"))
            .and_then(Value::as_object)
            .cloned()
        {
            if let Some(patch) = row.as_object() {
                original.extend(patch.clone());
                *row = Value::Object(original);
            }
        }
    }
}

pub(crate) fn save(db: &Path, expected: &Accounts, updated: &Accounts) -> Result<(), String> {
    updated.config.validate()?;
    if !(1..=31).contains(&updated.day) {
        return Err("账单日无效".into());
    }
    let (mut budgets, mut plans) = documents(db)?;
    let conflict = "原版配置已更新，请刷新后重新编辑";
    if &parse(&budgets, &plans)? != expected {
        return Err(conflict.into());
    }
    let mut next = updated.config.clone();
    let next_plans = std::mem::take(&mut next.plans);
    let mut previous = expected.config.clone();
    let previous_plans = std::mem::take(&mut previous.plans);
    let budget_changed = updated.day != expected.day || next != previous;
    let plans_changed = next_plans != previous_plans;
    let path = match (budget_changed, plans_changed) {
        (true, true) => return Err("请分别保存订阅和预算".into()),
        (false, false) => return Ok(()),
        (true, false) => {
            let mut value = serde_json::to_value(next).map_err(|_| "预算编码失败")?;
            let fields = value.as_object_mut().ok_or("预算格式无效")?;
            fields.remove("plans");
            fields.insert("billingCycleDay".into(), updated.day.into());
            if let Some(rules) = fields.get_mut("rules") {
                merge_rows(&budgets["rules"], rules);
            }
            budgets
                .as_object_mut()
                .ok_or("预算格式无效")?
                .append(fields);
            db.with_file_name(BUDGETS)
        }
        (false, true) => {
            let mut value = serde_json::to_value(next_plans).map_err(|_| "订阅编码失败")?;
            merge_rows(&plans, &mut value);
            plans = value;
            db.with_file_name(PLANS)
        }
    };
    if &parse(&budgets, &plans)? != updated {
        return Err("未能验证新配置".into());
    }
    let payload = if budget_changed { budgets } else { plans };
    let bytes = serde_json::to_vec_pretty(&payload).map_err(|_| "无法编码配置")?;
    if bytes.len() > 2 * 1024 * 1024 {
        return Err("文件过大，未保存".into());
    }
    let mut temporary = tempfile::NamedTempFile::new_in(path.parent().ok_or("配置目录无效")?)
        .map_err(|_| "无法创建配置临时文件")?;
    temporary
        .write_all(&bytes)
        .and_then(|_| temporary.as_file().sync_all())
        .map_err(|_| "写入配置失败")?;
    if &read(db)? != expected {
        return Err(conflict.into());
    }
    temporary
        .persist(&path)
        .map_err(|_| "替换配置失败，保留原文件")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::SubscriptionPlan;
    #[test]
    fn original_files_round_trip_without_mixing_sources_or_clobbering_other_fields() {
        let root = tempfile::tempdir().unwrap();
        let db = root.path().join("tokenscope.db");
        let budget = db.with_file_name(BUDGETS);
        let plans = db.with_file_name(PLANS);
        fs::write(&budget,r#"{"billingCycleDay":31,"quotaAlertsEnabled":false,"futureField":8,"rules":[{"id":"first","label":"每月","period":"monthly","toolId":null,"limitMicrousd":1500000,"enabled":true,"future":1}]}"#).unwrap();
        let original = read(&db).unwrap();
        assert_eq!(original.day, 31);
        assert!(!original.config.quota_alerts_enabled);
        assert!(!plans.exists());
        let mut next = original.clone();
        next.day = 15;
        next.config.rules[0].limit_microusd = 2_000_000;
        save(&db, &original, &next).unwrap();
        assert!(!plans.exists());
        let json = document(&budget, Value::Null).unwrap();
        assert_eq!(json["futureField"], 8);
        assert_eq!(json["rules"][0]["future"], 1);
        assert_eq!(json["billingCycleDay"], 15);
        assert!(json.get("plans").is_none());
        assert!(save(&db, &original, &next).is_err());
        let mut more = next.clone();
        more.config.plans.push(SubscriptionPlan {
            id: "subscription".into(),
            tool_id: Some("codex".into()),
            plan_name: "测试".into(),
            monthly_price_microusd: 20000000,
            billing_day: None,
            enabled: true,
        });
        save(&db, &next, &more).unwrap();
        assert_eq!(read(&db).unwrap(), more);
        let plan_json = document(&plans, Value::Null).unwrap();
        assert_eq!(plan_json[0]["planName"], "测试");
        assert_eq!(plan_json[0]["monthlyPriceMicrousd"], 20_000_000);
        assert_eq!(document(&budget, Value::Null).unwrap(), json);
        assert!(!db.exists());
        fs::write(&plans, b"{broken").unwrap();
        assert!(save(&db, &more, &next).is_err());
        assert_eq!(fs::read(&plans).unwrap(), b"{broken");
    }
}
