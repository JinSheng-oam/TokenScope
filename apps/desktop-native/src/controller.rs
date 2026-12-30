use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use tokenscope_local_store::DashboardSnapshot;

use crate::data::{OverviewSource, RangePreset, RangeSelection, SupplementalData};

const MAX_SNAPSHOT_CACHE_ENTRIES: usize = 16;

#[derive(Clone, Debug)]
pub struct OverviewData {
    pub snapshot: Arc<DashboardSnapshot>,
    pub heatmap_snapshot: Arc<DashboardSnapshot>,
    pub supplemental: SupplementalData,
    pub from_cache: bool,
}

#[derive(Clone, Debug)]
pub enum ControllerEvent {
    Loaded {
        generation: u64,
        key: String,
        selection: RangeSelection,
        data: OverviewData,
    },
    Unchanged {
        generation: u64,
        key: String,
    },
    Failed {
        generation: u64,
        key: String,
        selection: Option<RangeSelection>,
        message: String,
        blocking: bool,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum WorkKind {
    Load { force: bool },
    Probe,
}

#[derive(Clone, Debug)]
struct WorkRequest {
    generation: u64,
    key: String,
    selection: RangeSelection,
    kind: WorkKind,
}

#[derive(Default)]
struct WorkerShared {
    pending: Option<WorkRequest>,
    current_key: String,
    shutdown: bool,
}

#[derive(Clone)]
struct SnapshotCacheEntry {
    snapshot: Arc<DashboardSnapshot>,
    supplemental: SupplementalData,
    last_used: u64,
}

struct HeatmapCacheEntry {
    snapshot: Arc<DashboardSnapshot>,
    last_used: u64,
}

pub struct Controller {
    shared: Arc<(Mutex<WorkerShared>, Condvar)>,
    events: Receiver<ControllerEvent>,
    latest_generation: Arc<AtomicU64>,
    worker: Option<JoinHandle<()>>,
}

impl Controller {
    pub fn new(source: Arc<dyn OverviewSource>) -> Self {
        let shared = Arc::new((Mutex::new(WorkerShared::default()), Condvar::new()));
        let (event_tx, event_rx) = mpsc::channel();
        let latest_generation = Arc::new(AtomicU64::new(0));
        let worker_shared = Arc::clone(&shared);
        let worker_generation = Arc::clone(&latest_generation);
        let worker = thread::Builder::new()
            .name("tokenscope-overview-worker".to_owned())
            .spawn(move || {
                worker_loop(source, worker_shared, worker_generation, event_tx);
            })
            .expect("spawn overview worker");
        Self {
            shared,
            events: event_rx,
            latest_generation,
            worker: Some(worker),
        }
    }

    pub fn request(&self, selection: RangeSelection, force: bool) -> u64 {
        let generation = self.latest_generation.fetch_add(1, Ordering::SeqCst) + 1;
        let request = WorkRequest {
            generation,
            key: selection.request_key(),
            selection,
            kind: WorkKind::Load { force },
        };
        let (state, signal) = &*self.shared;
        let mut state = state.lock().expect("overview worker state");
        state.current_key = request.key.clone();
        state.pending = Some(request);
        signal.notify_one();
        generation
    }

    pub fn request_probe(&self) -> Option<u64> {
        let generation = self.latest_generation.load(Ordering::SeqCst);
        if generation == 0 {
            return None;
        }
        let (state, signal) = &*self.shared;
        let mut state = state.lock().expect("overview worker state");
        if state.pending.is_some() || state.shutdown {
            return None;
        }
        state.pending = Some(WorkRequest {
            generation,
            key: state.current_key.clone(),
            selection: RangeSelection::preset(RangePreset::All),
            kind: WorkKind::Probe,
        });
        signal.notify_one();
        Some(generation)
    }

    pub fn try_recv(&self) -> Option<ControllerEvent> {
        self.events.try_recv().ok()
    }

    pub fn recv_timeout(&self, timeout: Duration) -> Result<ControllerEvent, RecvTimeoutError> {
        self.events.recv_timeout(timeout)
    }
}

impl Drop for Controller {
    fn drop(&mut self) {
        let (state, signal) = &*self.shared;
        if let Ok(mut state) = state.lock() {
            state.shutdown = true;
            state.pending = None;
            signal.notify_one();
        }
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn worker_loop(
    source: Arc<dyn OverviewSource>,
    shared: Arc<(Mutex<WorkerShared>, Condvar)>,
    latest_generation: Arc<AtomicU64>,
    events: Sender<ControllerEvent>,
) {
    let mut snapshots = HashMap::<String, SnapshotCacheEntry>::new();
    let mut heatmap: Option<HeatmapCacheEntry> = None;
    let mut last_revision: Option<(u64, u64)> = None;
    let mut cache_tick = 0_u64;

    loop {
        let request = {
            let (state, signal) = &*shared;
            let mut state = state.lock().expect("overview worker state");
            loop {
                if state.shutdown {
                    return;
                }
                if let Some(request) = state.pending.take() {
                    break request;
                }
                state = signal.wait(state).expect("overview worker wait");
            }
        };

        if request.kind == WorkKind::Probe {
            match source.revision() {
                Ok(Some(revision)) => {
                    if last_revision == Some(revision)
                        && snapshots.contains_key(&request.key)
                        && heatmap.is_some()
                    {
                        if latest_generation.load(Ordering::SeqCst) == request.generation {
                            let _ = events.send(ControllerEvent::Unchanged {
                                generation: request.generation,
                                key: request.key,
                            });
                        }
                        continue;
                    }
                    last_revision = Some(revision);
                }
                Ok(None) => {}
                Err(message) => {
                    if latest_generation.load(Ordering::SeqCst) == request.generation {
                        let _ = events.send(ControllerEvent::Failed {
                            generation: request.generation,
                            key: request.key,
                            selection: None,
                            message,
                            blocking: false,
                        });
                    }
                    continue;
                }
            }
        }

        let outcome = load_request(
            source.as_ref(),
            &request,
            &mut snapshots,
            &mut heatmap,
            &mut cache_tick,
        );

        let is_shutdown = shared.0.lock().map(|state| state.shutdown).unwrap_or(true);
        if is_shutdown {
            return;
        }
        let is_current = latest_generation.load(Ordering::SeqCst) == request.generation;
        if is_current {
            match outcome {
                Ok(data) => {
                    let _ = events.send(ControllerEvent::Loaded {
                        generation: request.generation,
                        key: request.key,
                        selection: request.selection,
                        data,
                    });
                }
                Err(message) => {
                    let _ = events.send(ControllerEvent::Failed {
                        generation: request.generation,
                        key: request.key.clone(),
                        selection: Some(request.selection),
                        message,
                        blocking: true,
                    });
                }
            }
        }

        if let Ok(Some(revision)) = source.revision() {
            last_revision = Some(revision);
        }
    }
}

fn evict_old_snapshot_cache(cache: &mut HashMap<String, SnapshotCacheEntry>) {
    if cache.len() < MAX_SNAPSHOT_CACHE_ENTRIES {
        return;
    }
    if let Some(oldest_key) = cache
        .iter()
        .min_by_key(|(_, entry)| entry.last_used)
        .map(|(key, _)| key.clone())
    {
        cache.remove(&oldest_key);
    }
}

fn load_request(
    source: &dyn OverviewSource,
    request: &WorkRequest,
    snapshots: &mut HashMap<String, SnapshotCacheEntry>,
    heatmap: &mut Option<HeatmapCacheEntry>,
    cache_tick: &mut u64,
) -> Result<OverviewData, String> {
    let force = request.kind == WorkKind::Load { force: true };
    *cache_tick += 1;
    let tick = *cache_tick;

    let cached_snapshot = (!force)
        .then(|| snapshots.get(&request.key).cloned())
        .flatten();
    let (snapshot, supplemental, snapshot_from_cache) = if let Some(mut entry) = cached_snapshot {
        entry.last_used = tick;
        snapshots.insert(request.key.clone(), entry.clone());
        (entry.snapshot, entry.supplemental, true)
    } else {
        let snapshot = Arc::new(source.load_snapshot(&request.selection)?);
        let supplemental = source.load_supplemental(&request.selection)?;
        evict_old_snapshot_cache(snapshots);
        snapshots.insert(
            request.key.clone(),
            SnapshotCacheEntry {
                snapshot: Arc::clone(&snapshot),
                supplemental: supplemental.clone(),
                last_used: tick,
            },
        );
        (snapshot, supplemental, false)
    };

    let all_scope = request.selection.preset == RangePreset::All;
    let (heatmap_snapshot, heatmap_from_cache) = if all_scope {
        *heatmap = Some(HeatmapCacheEntry {
            snapshot: Arc::clone(&snapshot),
            last_used: tick,
        });
        (Arc::clone(&snapshot), snapshot_from_cache)
    } else if !force {
        if let Some(entry) = heatmap.as_mut() {
            entry.last_used = tick;
            (Arc::clone(&entry.snapshot), true)
        } else {
            let fresh = Arc::new(source.load_heatmap()?);
            *heatmap = Some(HeatmapCacheEntry {
                snapshot: Arc::clone(&fresh),
                last_used: tick,
            });
            (fresh, false)
        }
    } else {
        let fresh = Arc::new(source.load_heatmap()?);
        *heatmap = Some(HeatmapCacheEntry {
            snapshot: Arc::clone(&fresh),
            last_used: tick,
        });
        (fresh, false)
    };

    Ok(OverviewData {
        snapshot,
        heatmap_snapshot,
        supplemental,
        from_cache: snapshot_from_cache && heatmap_from_cache,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;
    use std::time::Instant;

    use chrono::NaiveDate;

    use crate::data::{CheckSummary, DemoSource, OverviewBundle};

    #[derive(Default)]
    struct Counters {
        snapshots: AtomicUsize,
        heatmaps: AtomicUsize,
        supplements: AtomicUsize,
    }

    struct FakeSource {
        inner: DemoSource,
        counters: Arc<Counters>,
        started: Mutex<Option<Sender<RangePreset>>>,
        delay_today_ms: AtomicU64,
        revision: (u64, u64),
    }

    impl FakeSource {
        fn new() -> Arc<Self> {
            let today = NaiveDate::from_ymd_opt(2026, 6, 18).unwrap();
            let now_ms = today
                .and_hms_opt(12, 0, 0)
                .unwrap()
                .and_utc()
                .timestamp_millis();
            Arc::new(Self {
                inner: DemoSource::with_clock(today, now_ms),
                counters: Arc::new(Counters::default()),
                started: Mutex::new(None),
                delay_today_ms: AtomicU64::new(0),
                revision: (42, 7),
            })
        }

        fn notify_started(&self, selection: RangePreset) {
            if let Ok(started) = self.started.lock() {
                if let Some(sender) = started.as_ref() {
                    let _ = sender.send(selection);
                }
            }
        }
    }

    impl OverviewSource for FakeSource {
        fn mode_label(&self) -> &'static str {
            self.inner.mode_label()
        }

        fn load_snapshot(&self, selection: &RangeSelection) -> Result<DashboardSnapshot, String> {
            self.counters.snapshots.fetch_add(1, Ordering::SeqCst);
            self.notify_started(selection.preset);
            if selection.preset == RangePreset::Today {
                thread::sleep(Duration::from_millis(
                    self.delay_today_ms.load(Ordering::SeqCst),
                ));
            }
            self.inner.load_snapshot(selection)
        }

        fn load_heatmap(&self) -> Result<DashboardSnapshot, String> {
            self.counters.heatmaps.fetch_add(1, Ordering::SeqCst);
            self.inner.load_heatmap()
        }

        fn load_supplemental(
            &self,
            selection: &RangeSelection,
        ) -> Result<SupplementalData, String> {
            self.counters.supplements.fetch_add(1, Ordering::SeqCst);
            self.inner.load_supplemental(selection)
        }

        fn revision(&self) -> Result<Option<(u64, u64)>, String> {
            Ok(Some(self.revision))
        }

        fn load(&self, selection: &RangeSelection) -> Result<OverviewBundle, String> {
            self.inner.load(selection)
        }

        fn check(&self) -> Result<CheckSummary, String> {
            self.inner.check()
        }
    }

    fn take_loaded(
        controller: &Controller,
        timeout: Duration,
    ) -> (u64, RangeSelection, OverviewData) {
        let deadline = Instant::now() + timeout;
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            let event = controller
                .recv_timeout(remaining)
                .expect("controller event");
            if let ControllerEvent::Loaded {
                generation,
                selection,
                data,
                ..
            } = event
            {
                return (generation, selection, data);
            }
        }
    }

    #[test]
    fn late_response_is_discarded_after_newer_selection() {
        let source = FakeSource::new();
        source.delay_today_ms.store(180, Ordering::SeqCst);
        let (started_tx, started_rx) = mpsc::channel();
        *source.started.lock().unwrap() = Some(started_tx);
        let controller = Controller::new(source.clone());
        let today = RangeSelection::preset(RangePreset::Today);
        let seven = RangeSelection::preset(RangePreset::SevenDays);
        controller.request(today, false);
        assert_eq!(
            started_rx.recv_timeout(Duration::from_secs(2)).unwrap(),
            RangePreset::Today
        );
        let generation = controller.request(seven.clone(), false);
        let (actual_generation, selection, _) = take_loaded(&controller, Duration::from_secs(3));
        assert_eq!(actual_generation, generation);
        assert_eq!(selection, seven);
        assert!(controller.recv_timeout(Duration::from_millis(80)).is_err());
    }

    #[test]
    fn cached_range_is_reused_and_heatmap_loads_separately_from_all_history() {
        let source = FakeSource::new();
        let controller = Controller::new(source.clone());
        let today = RangeSelection::preset(RangePreset::Today);
        let seven = RangeSelection::preset(RangePreset::SevenDays);
        let all = RangeSelection::preset(RangePreset::All);

        controller.request(today.clone(), false);
        let (_, _, first) = take_loaded(&controller, Duration::from_secs(2));
        assert!(!first.from_cache);
        assert_eq!(first.heatmap_snapshot.range, "all");

        controller.request(seven.clone(), false);
        let _ = take_loaded(&controller, Duration::from_secs(2));
        controller.request(today.clone(), false);
        let (_, _, cached) = take_loaded(&controller, Duration::from_secs(2));
        assert!(cached.from_cache);
        assert_eq!(source.counters.snapshots.load(Ordering::SeqCst), 2);
        assert_eq!(source.counters.heatmaps.load(Ordering::SeqCst), 1);

        controller.request(all, false);
        let _ = take_loaded(&controller, Duration::from_secs(2));
        assert_eq!(source.counters.heatmaps.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn unchanged_revision_probe_does_not_read_full_history() {
        let source = FakeSource::new();
        let controller = Controller::new(source.clone());
        controller.request(RangeSelection::preset(RangePreset::Today), false);
        let _ = take_loaded(&controller, Duration::from_secs(2));
        let before = source.counters.snapshots.load(Ordering::SeqCst);

        assert!(controller.request_probe().is_some());
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            match controller
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .expect("probe event")
            {
                ControllerEvent::Unchanged { .. } => break,
                ControllerEvent::Loaded { .. } => panic!("probe unexpectedly reloaded"),
                _ => {}
            }
        }
        assert_eq!(source.counters.snapshots.load(Ordering::SeqCst), before);
    }

    #[test]
    fn shutdown_stops_the_worker_thread() {
        let source = FakeSource::new();
        let controller = Controller::new(source);
        controller.request(RangeSelection::preset(RangePreset::Today), false);
        let _ = take_loaded(&controller, Duration::from_secs(2));
        drop(controller);
    }
}
