use super::query::{dashboard_key, query_agent_fresh};
use crate::{paths::database_path, state::DashboardWatch};
use std::{sync::atomic::Ordering, thread, time::Duration};
use tauri::{AppHandle, Emitter, Manager};
use tokenscope_local_store::LocalStore;

fn dashboard_visible(app: &AppHandle) -> bool {
    app.get_webview_window("main").is_some_and(|window| {
        window.is_visible().unwrap_or(true) && !window.is_minimized().unwrap_or(false)
    })
}

/// Poll only two revision counters. Checkpoint/quota writes push observations;
/// only usage, names or activity changes rebuild the full projection.
pub(crate) fn spawn_dashboard_watch(app: AppHandle) {
    thread::spawn(move || {
        let mut reader: Option<LocalStore> = None;
        let mut last_full = None;
        let mut last_observations = None;
        loop {
            thread::sleep(Duration::from_millis(1_200));
            if !dashboard_visible(&app) {
                crate::session_activity::stop_watching();
                reader = None;
                last_full = None;
                last_observations = None;
                continue;
            }
            if reader.is_none() {
                reader = database_path(&app)
                    .ok()
                    .and_then(|db| LocalStore::open_readonly(&db).ok());
            }
            let Some(store) = reader.as_ref() else {
                continue;
            };
            let (full, observations) = match store.dashboard_revisions() {
                Ok(revisions) => revisions,
                Err(error) => {
                    eprintln!("TokenScope revision watch warning: {error}");
                    reader = None;
                    continue;
                }
            };
            let watch = app.state::<DashboardWatch>();
            watch.revision.store(full, Ordering::Release);
            if last_full != Some(full) {
                let request = watch.request.lock().map(|r| r.clone()).unwrap_or_default();
                if request.range.is_empty() {
                    continue;
                }
                let key = dashboard_key(
                    &request.range,
                    request.start_date.as_deref(),
                    request.end_date.as_deref(),
                    0,
                );
                let claimed = watch
                    .refreshing
                    .lock()
                    .map(|mut r| r.insert(key.clone()))
                    .unwrap_or(false);
                if !claimed {
                    continue;
                }
                // Let a burst of source transactions settle before aggregating.
                thread::sleep(Duration::from_millis(800));
                if !dashboard_visible(&app) {
                    if let Ok(mut r) = watch.refreshing.lock() {
                        r.remove(&key);
                    }
                    continue;
                }
                let cached = watch.cache.lock().ok().and_then(|cache| {
                    cache
                        .get(&key)
                        .filter(|(entry, _)| {
                            entry.snapshot.data_revision == full
                                && chrono::DateTime::from_timestamp_millis(
                                    entry.snapshot.generated_at_ms,
                                )
                                .map(|at| at.with_timezone(&chrono::Local).date_naive())
                                    == Some(chrono::Local::now().date_naive())
                        })
                        .map(|(entry, _)| entry.clone())
                });
                let response = cached.map_or_else(
                    || {
                        query_agent_fresh(
                            &app,
                            &request.range,
                            0,
                            request.start_date.as_deref(),
                            request.end_date.as_deref(),
                        )
                    },
                    Ok,
                );
                if let Ok(mut r) = watch.refreshing.lock() {
                    r.remove(&key);
                }
                match response {
                    Ok(response) => {
                        let rev = response.snapshot.data_revision;
                        last_full = Some(rev);
                        if let Err(error) = app.emit("dashboard-updated", response) {
                            eprintln!("TokenScope dashboard push warning: {error}");
                        }
                    }
                    Err(error) => eprintln!("TokenScope dashboard push warning: {error}"),
                }
                // Failed queries keep their old revision and retry on the next tick.
            }
            if last_observations != Some(observations) {
                match store.dashboard_observations(chrono::Utc::now().timestamp_millis()) {
                    Ok(update) => {
                        if app.emit("dashboard-observations-updated", update).is_ok() {
                            last_observations = Some(observations);
                        }
                    }
                    Err(error) => eprintln!("TokenScope observation push warning: {error}"),
                }
            }
        }
    });
}

/// Warms the standard ranges once in the background so the first manual switch
/// hits the cache instead of paying for another cold aggregate.
pub(crate) fn spawn_dashboard_warmup(app: AppHandle) {
    if app
        .state::<DashboardWatch>()
        .warming
        .swap(true, Ordering::AcqRel)
    {
        return;
    }
    thread::spawn(move || {
        thread::sleep(Duration::from_secs(6));
        // Wide queries compete with navigation; load them on demand.
        for range in ["today", "7d"] {
            if !dashboard_visible(&app) {
                break;
            }
            let key = dashboard_key(range, None, None, 0);
            let cached = app
                .state::<DashboardWatch>()
                .cache
                .lock()
                .map(|cache| cache.contains_key(&key))
                .unwrap_or(true);
            if cached {
                continue;
            }
            let watch = app.state::<DashboardWatch>();
            let claimed = watch
                .refreshing
                .lock()
                .map(|mut r| r.insert(key.clone()))
                .unwrap_or(false);
            if !claimed {
                continue;
            }
            let _ = query_agent_fresh(&app, range, 0, None, None);
            if let Ok(mut r) = watch.refreshing.lock() {
                r.remove(&key);
            };
        }
        app.state::<DashboardWatch>()
            .warming
            .store(false, Ordering::Release);
    });
}
