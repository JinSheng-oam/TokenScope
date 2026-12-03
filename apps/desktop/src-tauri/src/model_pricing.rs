use crate::agent_control::{next_request_id, send_control_request};
use crate::paths::database_path;
use crate::state::DashboardWatch;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;
use std::time::Duration;
use tauri::{AppHandle, Manager};
use tokenscope_local_ipc::{
    PriceCatalogRefreshRequest, PriceCatalogRefreshResponse, PriceCatalogStatus,
    PRICE_CATALOG_STATUS_FILENAME,
};
use tokenscope_local_store::{LocalStore, ModelPriceEntry, PricingPreferences};

#[derive(Serialize)]
pub(crate) struct ModelPriceCatalog {
    updated_at_ms: Option<i64>,
    last_attempt_ms: Option<i64>,
    last_error: Option<String>,
    entries: Vec<ModelPriceEntry>,
    preferences: PricingPreferences,
}

const USD_CNY_QUOTE_URL: &str = "https://biquote.io/api/USDCNY";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct MarketTick {
    symbol: String,
    mid: f64,
    timestamp: String,
    stale: bool,
    market_state: String,
}

#[derive(Serialize)]
pub(crate) struct ExchangeRateQuote {
    rate: f64,
    quote_at_ms: i64,
    stale: bool,
    market_closed: bool,
}

fn parse_exchange_rate(bytes: &[u8]) -> Result<ExchangeRateQuote, String> {
    let tick: MarketTick = serde_json::from_slice(bytes).map_err(|_| "无法读取在线汇率报价")?;
    let quote_at_ms = chrono::DateTime::parse_from_rfc3339(&tick.timestamp)
        .map_err(|_| "在线汇率报价时间无效")?
        .timestamp_millis();
    if tick.symbol != "USDCNY" || !(0.000001..=1000.0).contains(&tick.mid) || quote_at_ms <= 0 {
        return Err("在线汇率报价无效".into());
    }
    Ok(ExchangeRateQuote {
        rate: tick.mid,
        quote_at_ms,
        stale: tick.stale,
        market_closed: tick.market_state == "closed",
    })
}

#[tauri::command]
pub(crate) async fn fetch_usd_cny_exchange_rate() -> Result<ExchangeRateQuote, String> {
    let client = reqwest::Client::builder()
        .user_agent("TokenScope")
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(8))
        .build()
        .map_err(|_| "无法初始化在线汇率查询")?;
    let mut response = client
        .get(USD_CNY_QUOTE_URL)
        .send()
        .await
        .map_err(|_| "无法连接在线汇率服务")?;
    if !response.status().is_success() {
        return Err(format!(
            "在线汇率服务返回 HTTP {}",
            response.status().as_u16()
        ));
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| "在线汇率报价读取失败")? {
        if bytes.len() + chunk.len() > 8192 {
            return Err("在线汇率报价响应过大".into());
        }
        bytes.extend_from_slice(&chunk);
    }
    parse_exchange_rate(&bytes)
}

fn read_price_status(db_path: &Path) -> PriceCatalogStatus {
    let Some(path) = db_path
        .parent()
        .map(|dir| dir.join(PRICE_CATALOG_STATUS_FILENAME))
    else {
        return PriceCatalogStatus::default();
    };
    let Ok(bytes) = fs::read(path) else {
        return PriceCatalogStatus::default();
    };
    serde_json::from_slice(&bytes).unwrap_or_default()
}

#[tauri::command]
pub(crate) async fn get_model_price_catalog(app: AppHandle) -> Result<ModelPriceCatalog, String> {
    let path = database_path(&app)?;
    tauri::async_runtime::spawn_blocking(move || {
        let preferences = PricingPreferences::read(&path).map_err(|error| error.to_string())?;
        let status = read_price_status(&path);
        if !path.exists() {
            return Ok(ModelPriceCatalog {
                updated_at_ms: status.last_success_ms,
                last_attempt_ms: status.last_attempt_ms,
                last_error: status.last_error,
                entries: Vec::new(),
                preferences,
            });
        }
        let store = LocalStore::open_readonly(&path).map_err(|error| error.to_string())?;
        let (updated_at_ms, entries) = store
            .active_model_price_catalog()
            .map_err(|error| error.to_string())?;
        let state = store.model_price_catalog_state().ok();
        let last_attempt_ms = status
            .last_attempt_ms
            .or_else(|| state.as_ref().and_then(|s| s.last_attempt_ms));
        Ok(ModelPriceCatalog {
            updated_at_ms: updated_at_ms.or(status.last_success_ms),
            last_attempt_ms,
            last_error: status.last_error,
            entries,
            preferences,
        })
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
pub(crate) async fn refresh_model_price_catalog(
    app: AppHandle,
) -> Result<PriceCatalogRefreshResponse, String> {
    let db = database_path(&app)?;
    let response = tauri::async_runtime::spawn_blocking(
        move || -> Result<PriceCatalogRefreshResponse, String> {
            let request_id = next_request_id();
            let request = PriceCatalogRefreshRequest {
                request_id: request_id.clone(),
            };
            let response: PriceCatalogRefreshResponse = send_control_request(
                &db,
                "price-refresh-request-",
                "price-refresh-response-",
                &request_id,
                &request,
                Duration::from_secs(28),
                "价格目录刷新",
            )?;
            if response.request_id != request_id {
                return Err("Agent 价格刷新响应标识不匹配".into());
            }
            if let Some(error) = response.error.as_deref() {
                return Err(error.to_owned());
            }
            Ok(response)
        },
    )
    .await
    .map_err(|error| error.to_string())??;

    if let Ok(mut cache) = app.state::<DashboardWatch>().cache.lock() {
        cache.clear();
    }
    if let Ok(mut cache) = app.state::<DashboardWatch>().session_pages.lock() {
        cache.clear();
    }
    Ok(response)
}

#[tauri::command]
pub(crate) async fn save_model_pricing_preferences(
    app: AppHandle,
    preferences: PricingPreferences,
) -> Result<(), String> {
    let path = database_path(&app)?;
    tauri::async_runtime::spawn_blocking(move || {
        preferences.write(&path).map_err(|error| error.to_string())
    })
    .await
    .map_err(|error| error.to_string())??;
    if let Ok(mut cache) = app.state::<DashboardWatch>().cache.lock() {
        cache.clear();
    }
    if let Ok(mut cache) = app.state::<DashboardWatch>().session_pages.lock() {
        cache.clear();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_the_reference_mid_with_closed_market_metadata() {
        let response = br#"{"symbol":"USDCNY","mid":6.60755,
            "timestamp":"2026-12-03T04:10:45Z","stale":true,"marketState":"closed"}"#;
        let quote = parse_exchange_rate(response).unwrap();
        assert_eq!(quote.rate, 6.60755);
        assert_eq!(quote.quote_at_ms, 1_796_271_045_000);
        assert!(quote.market_closed && quote.stale);
    }

    #[test]
    fn rejects_a_different_pair_or_invalid_price() {
        for (symbol, rate) in [("USDCNH", 6.6), ("USDCNY", 0.0)] {
            let response = format!(
                r#"{{"symbol":"{symbol}","mid":{rate},"timestamp":"2026-12-03T04:10:45Z","stale":false,"marketState":"open"}}"#
            );
            assert!(parse_exchange_rate(response.as_bytes()).is_err());
        }
    }
}
