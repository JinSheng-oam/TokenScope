mod query;
mod watch;

use crate::state::DashboardWatch;
use query::{query_agent, query_agent_session_analysis, request_agent_session_delete};
use std::sync::atomic::Ordering;
use tauri::{AppHandle, Manager};
use tokenscope_local_ipc::{DashboardResponse, SessionAnalysisResponse, SessionDeleteResponse};
use tokenscope_local_store::{LocalStore, ModelActivityBreakdown};

pub(crate) use query::query_agent_fresh;
pub(crate) use watch::{spawn_dashboard_warmup, spawn_dashboard_watch};

#[tauri::command]
pub(crate) async fn get_model_activity(
    app: AppHandle,
    from_ms: Option<i64>,
    to_ms: Option<i64>,
) -> Result<Vec<ModelActivityBreakdown>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let db = crate::paths::database_path(&app)?;
        let store =
            LocalStore::open_readonly(&db).map_err(|error| format!("查询模型活动失败：{error}"))?;
        let (revision, _) = store
            .dashboard_revisions()
            .map_err(|error| format!("查询模型活动失败：{error}"))?;
        let watch = app.state::<DashboardWatch>();
        watch.revision.store(revision, Ordering::Release);
        let cache_key = format!(
            "{revision}|{}|{}",
            from_ms.map(|value| value.to_string()).unwrap_or_default(),
            to_ms.map(|value| value.to_string()).unwrap_or_default()
        );
        if let Some(cached) = watch
            .model_activity
            .lock()
            .ok()
            .and_then(|cache| cache.get(&cache_key).cloned())
        {
            return Ok(cached);
        }
        let result = store
            .model_activity_breakdown(from_ms, to_ms)
            .map_err(|error| format!("查询模型活动失败：{error}"))?;
        if let Ok(mut cache) = watch.model_activity.lock() {
            if cache.len() >= 24 && !cache.contains_key(&cache_key) {
                cache.clear();
            }
            cache.insert(cache_key, result.clone());
        }
        Ok(result)
    })
    .await
    .map_err(|error| format!("模型活动查询任务失败：{error}"))?
}
#[tauri::command]
pub(crate) async fn delete_session(
    app: AppHandle,
    tool_id: String,
    session_id: String,
) -> Result<SessionDeleteResponse, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let response = request_agent_session_delete(&app, &tool_id, &session_id)?;
        if let Ok(mut cache) = app.state::<DashboardWatch>().cache.lock() {
            cache.clear();
        }
        if let Ok(mut cache) = app.state::<DashboardWatch>().session_filter_options.lock() {
            cache.clear();
        }
        if let Ok(mut cache) = app.state::<DashboardWatch>().session_pages.lock() {
            cache.clear();
        }
        if let Ok(mut cache) = app.state::<DashboardWatch>().model_activity.lock() {
            cache.clear();
        }
        Ok(response)
    })
    .await
    .map_err(|e| format!("会话删除任务失败：{e}"))?
}

#[tauri::command]
pub(crate) async fn get_dashboard_snapshot(
    app: AppHandle,
    range: String,
    session_offset: u64,
    watch: Option<bool>,
    start_date: Option<String>,
    end_date: Option<String>,
) -> Result<DashboardResponse, String> {
    tauri::async_runtime::spawn_blocking(move || {
        query_agent(
            &app,
            &range,
            session_offset,
            start_date.as_deref(),
            end_date.as_deref(),
            watch.unwrap_or(true),
        )
    })
    .await
    .map_err(|e| format!("Dashboard 查询任务失败：{e}"))?
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub(crate) async fn get_session_analysis(
    app: AppHandle,
    range: String,
    session_offset: u64,
    search: Option<String>,
    session_limit: Option<u32>,
    tool_id: Option<String>,
    model_id: Option<String>,
    project_id: Option<String>,
    start_date: Option<String>,
    end_date: Option<String>,
) -> Result<SessionAnalysisResponse, String> {
    tauri::async_runtime::spawn_blocking(move || {
        query_agent_session_analysis(
            &app,
            &range,
            session_offset,
            search.as_deref(),
            session_limit,
            tool_id.as_deref(),
            model_id.as_deref(),
            project_id.as_deref(),
            start_date.as_deref(),
            end_date.as_deref(),
        )
    })
    .await
    .map_err(|e| format!("会话查询任务失败：{e}"))?
}
