use crate::{
    background_quota::QuotaWorkers,
    collection::{collect_once, CollectionOptions},
    pricing, session_control, shutdown, sync,
};
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use std::{
    fs,
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    thread,
    time::{Duration, Instant},
};
use tokenscope_local_store::LocalStore;

pub(super) struct DaemonOptions<'a> {
    pub(super) interval: u64,
    pub(super) stop: Arc<AtomicBool>,
    pub(super) shutdown_file: Option<&'a Path>,
    pub(super) refresh_antigravity_quota: bool,
    pub(super) refresh_codex_quota: bool,
    pub(super) sync_enabled: bool,
    pub(super) sync_hub_url: Option<&'a str>,
    pub(super) sync_config_path: Option<&'a Path>,
    pub(super) sync_webdav_config_path: Option<&'a Path>,
}

impl DaemonOptions<'_> {
    fn shutdown_requested(&self) -> bool {
        self.stop.load(Ordering::Relaxed) || shutdown::consume(self.shutdown_file)
    }
}

fn sleep_interruptible(
    options: &DaemonOptions<'_>,
    seconds: u64,
    store: &mut LocalStore,
    db_path: &Path,
    quotas: &QuotaWorkers,
    poll_interval: Duration,
) -> bool {
    let deadline = Instant::now() + Duration::from_secs(seconds);
    loop {
        if options.shutdown_requested() {
            return true;
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return false;
        }
        if let Err(error) = session_control::process_pending_requests(store, db_path) {
            eprintln!("TokenScope session control warning: {error}");
        }
        quotas.persist_pending(store);
        thread::park_timeout(poll_interval.min(deadline.saturating_duration_since(Instant::now())));
    }
}

fn watch_controls(
    db: &Path,
    shutdown_file: Option<&Path>,
) -> Result<RecommendedWatcher, Box<dyn std::error::Error>> {
    let directory = session_control::control_directory(db)?;
    fs::create_dir_all(&directory)?;
    let shutdown_name = shutdown_file
        .and_then(Path::file_name)
        .map(|name| name.to_owned());
    let daemon = thread::current();
    let mut watcher = notify::recommended_watcher(move |result: notify::Result<Event>| {
        if result.is_err()
            || result.is_ok_and(|event| {
                !matches!(event.kind, EventKind::Access(_) | EventKind::Remove(_))
                    && event.paths.iter().any(|path| {
                        session_control::is_request_path(path)
                            || shutdown_name
                                .as_deref()
                                .is_some_and(|name| path.file_name() == Some(name))
                    })
            })
        {
            daemon.unpark();
        }
    })?;
    watcher.watch(&directory, RecursiveMode::NonRecursive)?;
    if let Some(parent) = shutdown_file.and_then(Path::parent) {
        let parent = if parent.as_os_str().is_empty() {
            Path::new(".")
        } else {
            parent
        };
        if parent != directory {
            watcher.watch(parent, RecursiveMode::NonRecursive)?;
        }
    }
    Ok(watcher)
}

pub(super) fn run(
    store: &mut LocalStore,
    collection: &CollectionOptions<'_>,
    db: &Path,
    device: &str,
    options: DaemonOptions<'_>,
) -> Result<(), Box<dyn std::error::Error>> {
    let stop_for_signal = options.stop.clone();
    let daemon = thread::current();
    ctrlc::set_handler(move || {
        stop_for_signal.store(true, Ordering::Relaxed);
        daemon.unpark();
    })?;
    if options.shutdown_requested() {
        return Ok(());
    }
    let watcher = watch_controls(db, options.shutdown_file).ok();
    // Keep polling as a fallback for missed filesystem events.
    let poll_interval = if watcher.is_some() {
        Duration::from_secs(2)
    } else {
        Duration::from_millis(500)
    };
    let quotas = QuotaWorkers::start(
        store,
        options.refresh_codex_quota,
        options.refresh_antigravity_quota,
    );
    let mut cached_hub_client = None;
    let mut consecutive_failures = 0_u32;
    let mut antigravity_cache = Default::default();
    while !options.shutdown_requested() {
        if let Err(error) = session_control::process_pending_requests(store, db) {
            eprintln!("TokenScope session control warning: {error}");
        }
        quotas.persist_pending(store);
        if options.shutdown_requested() {
            break;
        }
        if collection.codex
            || collection.claude
            || collection.antigravity
            || collection.deepseek_harness
            || collection.pi
        {
            pricing::refresh_if_due(store, db);
            if options.shutdown_requested() {
                break;
            }
            match collect_once(store, collection, &mut antigravity_cache) {
                Ok(()) => consecutive_failures = 0,
                Err(err) => {
                    consecutive_failures = consecutive_failures.saturating_add(1);
                    eprintln!("TokenScope scan error (retry #{consecutive_failures}): {err}");
                }
            }
        }
        if options.shutdown_requested() {
            break;
        }
        quotas.persist_pending(store);
        if options.shutdown_requested() {
            break;
        }
        if options.sync_enabled {
            let mut hub_active = false;
            // 1. Hub Sync
            match sync::resolve_sync_hub_url(options.sync_hub_url, options.sync_config_path) {
                Ok(Some(raw_url)) => {
                    hub_active = true;
                    match sync::prepare_hub_session(&raw_url, device, &mut cached_hub_client) {
                        Ok((client, token)) => {
                            match sync::push_hub_session(store, &client, &token) {
                                Ok(_) if options.shutdown_requested() => break,
                                Ok(report) => {
                                    match sync::pull_hub_session(store, &client, &token) {
                                        Ok(pulled) => {
                                            if report.acknowledged > 0
                                                || report.uploaded > 0
                                                || report.unchanged > 0
                                                || pulled > 0
                                            {
                                                println!("sync uploaded={} unchanged={} acknowledged={} blocked={} remaining_due={} remote_changes_applied={}",
                                                    report.uploaded, report.unchanged, report.acknowledged, report.blocked, report.remaining_due, pulled);
                                            }
                                        }
                                        Err(err) => eprintln!("TokenScope pull deferred: {err}"),
                                    }
                                }
                                Err(err) => eprintln!("TokenScope sync deferred: {err}"),
                            }
                        }
                        Err(err) => eprintln!("TokenScope sync deferred: {err}"),
                    }
                }
                Ok(None) => cached_hub_client = None, // No Hub has been paired on this device yet.
                Err(err) => eprintln!("TokenScope sync configuration invalid: {err}"),
            }
            if options.shutdown_requested() {
                break;
            }

            // 2. WebDAV Sync (mutually exclusive with active Hub sync because both share sync_outbox)
            if hub_active {
                if let Ok(Some(_)) = sync::resolve_webdav_config(options.sync_webdav_config_path) {
                    eprintln!("TokenScope WebDAV sync paused while Hub sync is active (shared sync_outbox)");
                }
            } else {
                match sync::resolve_webdav_config(options.sync_webdav_config_path) {
                    Ok(Some(config)) => {
                        let identity = store.identity().unwrap_or(None);
                        let display_name = identity
                            .as_ref()
                            .map(|i| i.display_name.as_str())
                            .unwrap_or("This device");
                        let time_zone = identity
                            .as_ref()
                            .map(|i| i.time_zone.as_str())
                            .unwrap_or("UTC");
                        match sync::sync_webdav_device_once(
                            store,
                            &config,
                            device,
                            display_name,
                            time_zone,
                        ) {
                            Ok((report, devices)) => {
                                if report.uploaded_records > 0 || report.pulled_records > 0 {
                                    println!(
                                    "webdav sync uploaded_records={} uploaded_batches={} pulled_records={} pulled_batches={} remaining_due={} remote_devices={}",
                                    report.uploaded_records,
                                    report.uploaded_batches,
                                    report.pulled_records,
                                    report.pulled_batches,
                                    report.remaining_due,
                                    devices.len()
                                );
                                }
                            }
                            Err(err) => eprintln!("TokenScope WebDAV sync deferred: {err}"),
                        }
                    }
                    Ok(None) => {} // WebDAV not configured or disabled
                    Err(err) => eprintln!("TokenScope WebDAV configuration invalid: {err}"),
                }
            }
        }
        let backoff = if consecutive_failures == 0 {
            options.interval
        } else {
            options
                .interval
                .saturating_mul(1_u64 << consecutive_failures.min(4))
                .min(300)
        };
        if sleep_interruptible(&options, backoff, store, db, &quotas, poll_interval) {
            break;
        }
    }
    println!("TokenScope stopped cleanly");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renamed_control_request_wakes_a_parked_daemon() {
        let root = tempfile::tempdir().unwrap();
        let db = root.path().join("usage.db");
        let directory = session_control::control_directory(&db).unwrap();
        let (ready, registered) = std::sync::mpsc::channel();
        let daemon = thread::spawn(move || {
            let _watcher = watch_controls(&db, None).unwrap();
            let started = Instant::now();
            ready.send(()).unwrap();
            thread::park_timeout(Duration::from_secs(5));
            assert!(started.elapsed() < Duration::from_secs(5));
        });
        registered.recv_timeout(Duration::from_secs(5)).unwrap();
        let temporary = directory.join("request-demo.tmp");
        fs::write(&temporary, b"{}").unwrap();
        fs::rename(temporary, directory.join("request-demo.json")).unwrap();
        daemon.join().unwrap();
    }
}
