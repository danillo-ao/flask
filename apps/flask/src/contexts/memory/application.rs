//! Casos de uso do monitor de memória (SPEC-0006).
use super::domain::{
    AllocationSnapshot, ClassStats, GcEvent, GcSpace, MemorySample, MemoryTimeline, RetainingPath, RetentionState,
    SnapshotStore,
};
use crate::contexts::bridge::public::BridgeEvent;
use crate::contexts::session::public::SessionEvent;
use crate::shared_kernel::{EventBus, IsolateRef, SessionId, SourceLocation, as_event, now_ms};
use async_trait::async_trait;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::mpsc;
use tokio::task::{AbortHandle, JoinHandle};

pub const POLL_INTERVAL: Duration = Duration::from_secs(1);

/// `getMemoryUsage` of the isolate, in bytes.
#[derive(Clone, Copy, Debug)]
pub struct HeapUsage {
    pub usage: i64,
    pub capacity: i64,
    pub external: i64,
}

/// Anticorruption port over the VM memory calls (SPEC-0006 section 7).
#[async_trait]
pub trait MemoryGateway: Send + Sync {
    async fn heap_usage(&self, id: &SessionId, isolate_id: &str) -> Result<HeapUsage, String>;
    /// `getProcessMemoryUsage`: the RSS in bytes.
    async fn rss(&self, id: &SessionId) -> Result<i64, String>;
    async fn allocation_profile(&self, id: &SessionId, isolate_id: &str, gc: bool) -> Result<Vec<ClassStats>, String>;
    /// `getInstances` with limit 1: the id of a live instance, `None` when there is none (SPEC-0032).
    async fn sample_instance(&self, id: &SessionId, isolate_id: &str, class_id: &str)
    -> Result<Option<String>, String>;
    async fn retaining_path(&self, id: &SessionId, isolate_id: &str, target_id: &str) -> Result<RetainingPath, String>;
    async fn class_location(
        &self,
        id: &SessionId,
        isolate_id: &str,
        class_id: &str,
    ) -> Result<Option<SourceLocation>, String>;
    /// Listens to the `GC` stream; the receiver ends when the connection does.
    async fn watch_gc(&self, id: &SessionId) -> Result<mpsc::UnboundedReceiver<GcEvent>, String>;
}

#[derive(Clone, Default)]
pub struct MemoryView {
    pub samples: Vec<MemorySample>,
    pub gcs: Vec<GcEvent>,
    pub snapshots: Vec<AllocationSnapshot>,
    pub busy: bool,
    pub failure: Option<String>,
}

struct Mem {
    timeline: MemoryTimeline,
    snapshots: SnapshotStore,
    main: IsolateRef,
    connected: bool,
    timer: Option<AbortHandle>,
    polling: bool,
    busy: bool,
    failure: Option<String>,
    gc_task: Option<AbortHandle>,
}

/// Samples the memory of each connected session and keeps its allocation profiles.
// shortcut: state of ended sessions stays until exit (about 1 MB each); drop it
// when Session publishes an eviction event.
pub struct MemoryService {
    gateway: Arc<dyn MemoryGateway>,
    bus: EventBus,
    poll_interval: Duration,
    mems: Mutex<HashMap<SessionId, Mem>>,
}

impl MemoryService {
    pub fn new(gateway: Arc<dyn MemoryGateway>, bus: EventBus, poll_interval: Duration) -> Arc<Self> {
        Arc::new(Self { gateway, bus, poll_interval, mems: Mutex::default() })
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<SessionId, Mem>> {
        self.mems.lock().expect("memory state poisoned")
    }

    pub fn start(self: &Arc<Self>) -> JoinHandle<()> {
        let this = self.clone();
        let mut sub = self.bus.subscribe();
        tokio::spawn(async move {
            while let Some(ev) = sub.next().await {
                match as_event::<SessionEvent>(&ev) {
                    Some(SessionEvent::Connected { session_id, main_isolate, .. }) => {
                        this.on_connected(session_id, main_isolate)
                    }
                    Some(SessionEvent::MainIsolateChanged { session_id, current, .. }) => {
                        if let Some(m) = this.lock().get_mut(session_id) {
                            m.main = current.clone(); // the next sample reads the new isolate
                        }
                    }
                    Some(SessionEvent::Disconnected { session_id }) => {
                        if let Some(m) = this.lock().get_mut(session_id) {
                            m.connected = false;
                            m.stop_tasks();
                        }
                    }
                    _ => {}
                }
            }
        })
    }

    pub fn stop(&self) {
        for m in self.lock().values_mut() {
            m.stop_tasks();
        }
    }

    fn on_connected(self: &Arc<Self>, id: &SessionId, main: &IsolateRef) {
        {
            let mut mems = self.lock();
            if mems.contains_key(id) {
                return;
            }
            mems.insert(
                id.clone(),
                Mem {
                    timeline: MemoryTimeline::new(id.clone()),
                    snapshots: SnapshotStore::default(),
                    main: main.clone(),
                    connected: true,
                    timer: None,
                    polling: false,
                    busy: false,
                    failure: None,
                    gc_task: None,
                },
            );
        }
        self.spawn_gc_watch(id.clone());
        self.schedule(id, Duration::ZERO);
    }

    fn spawn_gc_watch(self: &Arc<Self>, id: SessionId) {
        let (this, key) = (self.clone(), id.clone());
        let task = tokio::spawn(async move {
            let Ok(mut rx) = this.gateway.watch_gc(&key).await else { return }; // no GC markers; sampling goes on
            while let Some(gc) = rx.recv().await {
                if let Some(m) = this.lock().get_mut(&key) {
                    this.bus.publish(m.timeline.add_gc(gc));
                }
            }
        });
        if let Some(m) = self.lock().get_mut(&id) {
            m.gc_task = Some(task.abort_handle());
        }
    }

    // One chain at a time: the next cycle starts only after the previous ended (SPEC-0006 section 7).
    fn schedule(self: &Arc<Self>, id: &SessionId, delay: Duration) {
        let mut mems = self.lock();
        let Some(m) = mems.get_mut(id).filter(|m| m.connected && m.timer.is_none() && !m.polling) else { return };
        let (this, id) = (self.clone(), id.clone());
        m.timer = Some(
            tokio::spawn(async move {
                tokio::time::sleep(delay).await;
                this.poll(id).await;
            })
            .abort_handle(),
        );
    }

    async fn poll(self: Arc<Self>, id: SessionId) {
        let isolate_id = {
            let mut mems = self.lock();
            let Some(m) = mems.get_mut(&id) else { return };
            m.timer = None;
            m.polling = true;
            m.main.id.clone()
        };
        let sample = self.sample(&id, &isolate_id).await; // a failure is transient: next cycle retries
        {
            let mut mems = self.lock();
            let Some(m) = mems.get_mut(&id) else { return };
            m.polling = false;
            if let Some(s) = sample {
                self.add_sample(m, s);
            }
        }
        self.schedule(&id, self.poll_interval);
    }

    async fn sample(&self, id: &SessionId, isolate_id: &str) -> Option<MemorySample> {
        let h = self.gateway.heap_usage(id, isolate_id).await.ok()?;
        let rss = self.gateway.rss(id).await.ok(); // CA-04: the other series go on without it
        Some(MemorySample {
            timestamp: now_ms(),
            heap_usage: h.usage,
            heap_capacity: h.capacity,
            external_usage: h.external,
            rss,
        })
    }

    fn add_sample(&self, m: &mut Mem, s: MemorySample) {
        if let Some(e) = m.timeline.add_sample(s) {
            self.bus.publish(e);
        }
    }

    pub fn view(&self, id: &SessionId) -> MemoryView {
        let mems = self.lock();
        let Some(m) = mems.get(id) else { return MemoryView::default() };
        MemoryView {
            samples: m.timeline.samples(),
            gcs: m.timeline.gcs(),
            snapshots: m.snapshots.all(),
            busy: m.busy,
            failure: m.failure.clone(),
        }
    }

    /// Runs a full GC in the app, then samples right away (SPEC-0006 CA-05).
    pub async fn force_gc(&self, id: &SessionId) {
        let Some(isolate_id) = self.begin(id) else { return };
        let result = self.gateway.allocation_profile(id, &isolate_id, true).await;
        let sample = if result.is_ok() { self.sample(id, &isolate_id).await } else { None };
        let mut mems = self.lock();
        let Some(m) = mems.get_mut(id) else { return };
        if result.is_ok() {
            // shortcut: the VM may report the same collection on the GC stream; both markers show.
            let gc = GcEvent { timestamp: now_ms(), space: GcSpace::Old, reason: Some("manual".into()) };
            self.bus.publish(m.timeline.add_gc(gc));
        }
        if let Some(s) = sample {
            self.add_sample(m, s);
        }
        m.end(result.err());
    }

    /// Captures an allocation profile, optionally after a full GC.
    pub async fn capture_snapshot(&self, id: &SessionId, gc_before: bool) {
        let Some(isolate_id) = self.begin(id) else { return };
        let result = self.gateway.allocation_profile(id, &isolate_id, gc_before).await;
        let mut mems = self.lock();
        let Some(m) = mems.get_mut(id) else { return };
        let failure = match result {
            Ok(classes) => {
                m.snapshots.add(now_ms(), gc_before, classes);
                None
            }
            Err(e) => Some(e),
        };
        m.end(failure);
    }

    /// "Ver retenção" (SPEC-0032): a live instance of `class_id` and its retaining path, kept in
    /// profile `snapshot`.
    pub async fn show_retention(&self, id: &SessionId, snapshot: u32, class_id: &str) {
        let Some(isolate_id) = self.retention_state(id, snapshot, class_id, RetentionState::Loading) else { return };
        let state = match self.gateway.sample_instance(id, &isolate_id, class_id).await {
            Ok(None) => RetentionState::NoInstances,
            Ok(Some(target)) => match self.gateway.retaining_path(id, &isolate_id, &target).await {
                Ok(path) => RetentionState::Found(path),
                Err(e) => RetentionState::Failed(e),
            },
            Err(e) => RetentionState::Failed(e),
        };
        self.retention_state(id, snapshot, class_id, state);
    }

    /// Stores `state`; returns the main isolate when the session is connected.
    fn retention_state(&self, id: &SessionId, snapshot: u32, class_id: &str, state: RetentionState) -> Option<String> {
        let mut mems = self.lock();
        let m = mems.get_mut(id).filter(|m| m.connected)?;
        if let Some(e) = m.snapshots.set_retention(id, snapshot, class_id, state) {
            self.bus.publish(e);
        }
        Some(m.main.id.clone())
    }

    /// Opens the declaration of a class of the retaining path in the IDE.
    pub async fn open_class(&self, id: &SessionId, class_id: &str) {
        let Some(isolate_id) = self.lock().get(id).filter(|m| m.connected).map(|m| m.main.id.clone()) else {
            return;
        };
        if let Ok(Some(location)) = self.gateway.class_location(id, &isolate_id, class_id).await {
            self.bus.publish(BridgeEvent::SourceLocationRequested { session_id: id.clone(), location });
        }
    }

    /// Marks the session busy and returns its main isolate; `None` if busy or not connected.
    fn begin(&self, id: &SessionId) -> Option<String> {
        let mut mems = self.lock();
        let m = mems.get_mut(id).filter(|m| m.connected && !m.busy)?;
        m.busy = true;
        m.failure = None;
        Some(m.main.id.clone())
    }
}

impl Mem {
    fn end(&mut self, failure: Option<String>) {
        self.busy = false;
        self.failure = failure;
    }

    fn stop_tasks(&mut self) {
        for t in [self.timer.take(), self.gc_task.take()].into_iter().flatten() {
            t.abort();
        }
    }
}
