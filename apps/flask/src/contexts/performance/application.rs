//! Casos de uso de performance de frames (SPEC-0007).
use super::domain::{
    DebugOverlays, FrameStats, FrameTimeline, FrameTiming, Micros, Overlay, RefreshRate, TimelineTrace,
};
use crate::contexts::session::public::SessionEvent;
use crate::shared_kernel::{EventBus, IsolateRef, SessionId, as_event};
use async_trait::async_trait;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use tokio::sync::mpsc;
use tokio::task::{AbortHandle, JoinHandle};

/// Anticorruption port over the VM Service calls of SPEC-0007 section 7.
#[async_trait]
pub trait PerformanceGateway: Send + Sync {
    /// Listens to `Flutter.Frame` on the `Extension` stream; the receiver ends with the connection.
    async fn watch_frames(&self, id: &SessionId) -> Result<mpsc::UnboundedReceiver<FrameTiming>, String>;
    /// `fps` of the first view.
    async fn refresh_rate(&self, id: &SessionId) -> Result<f64, String>;
    /// `setVMTimelineFlags`, so frames have timeline events.
    async fn enable_timeline(&self, id: &SessionId) -> Result<(), String>;
    async fn timeline(&self, id: &SessionId, origin: Micros, extent: Micros) -> Result<TimelineTrace, String>;
    /// Calls the overlay extension; `None` reads the state without changing it. Returns the state after the call.
    async fn overlay(
        &self,
        id: &SessionId,
        isolate_id: &str,
        overlay: Overlay,
        enabled: Option<bool>,
    ) -> Result<bool, String>;
}

/// The trace of the frame the user selected.
#[derive(Clone, Debug, PartialEq)]
pub enum FrameTrace {
    Loading,
    Ready(TimelineTrace),
    Failed(String),
}

#[derive(Clone, Default)]
pub struct PerformanceView {
    pub frames: Vec<FrameTiming>,
    /// Sequence number of `frames[0]` (see `FrameTimeline::first_seq`).
    pub first_seq: u64,
    pub stats: FrameStats,
    pub refresh_rate: RefreshRate,
    pub paused: bool,
    pub overlays: DebugOverlays,
    pub selected: Option<(i64, FrameTrace)>,
    pub failure: Option<String>,
}

struct Perf {
    timeline: FrameTimeline,
    main: IsolateRef,
    connected: bool,
    overlays: DebugOverlays,
    selected: Option<(i64, FrameTrace)>,
    failure: Option<String>,
    frames_task: Option<AbortHandle>,
}

/// Records the frames of each connected session and drives the overlays.
// shortcut: state of ended sessions stays until exit (at most ~200 KB of frames each); drop it
// when Session publishes an eviction event.
pub struct PerformanceService {
    gateway: Arc<dyn PerformanceGateway>,
    bus: EventBus,
    perfs: Mutex<HashMap<SessionId, Perf>>,
}

impl PerformanceService {
    pub fn new(gateway: Arc<dyn PerformanceGateway>, bus: EventBus) -> Arc<Self> {
        Arc::new(Self { gateway, bus, perfs: Mutex::default() })
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<SessionId, Perf>> {
        self.perfs.lock().expect("performance state poisoned")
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
                        if let Some(p) = this.lock().get_mut(session_id) {
                            p.main = current.clone();
                        }
                        this.spawn_probe(session_id.clone(), false);
                    }
                    Some(SessionEvent::Disconnected { session_id }) => {
                        if let Some(p) = this.lock().get_mut(session_id) {
                            p.connected = false;
                            p.stop_tasks();
                        }
                    }
                    _ => {}
                }
            }
        })
    }

    pub fn stop(&self) {
        for p in self.lock().values_mut() {
            p.stop_tasks();
        }
    }

    fn on_connected(self: &Arc<Self>, id: &SessionId, main: &IsolateRef) {
        {
            let mut perfs = self.lock();
            if perfs.contains_key(id) {
                return;
            }
            perfs.insert(
                id.clone(),
                Perf {
                    timeline: FrameTimeline::new(id.clone()),
                    main: main.clone(),
                    connected: true,
                    overlays: DebugOverlays::default(),
                    selected: None,
                    failure: None,
                    frames_task: None,
                },
            );
        }
        self.spawn_frames(id.clone());
        self.spawn_probe(id.clone(), true);
    }

    fn spawn_frames(self: &Arc<Self>, id: SessionId) {
        let (this, key) = (self.clone(), id.clone());
        let task = tokio::spawn(async move {
            let rx = this.gateway.watch_frames(&key).await;
            let mut rx = match rx {
                Ok(rx) => rx,
                Err(e) => return this.fail(&key, e),
            };
            while let Some(frame) = rx.recv().await {
                if let Some(e) = this.lock().get_mut(&key).and_then(|p| p.timeline.record(frame)) {
                    this.bus.publish(e);
                }
            }
        });
        if let Some(p) = self.lock().get_mut(&id) {
            p.frames_task = Some(task.abort_handle());
        }
    }

    /// Timeline flags (only on connect), refresh rate and the overlays' initial state.
    fn spawn_probe(self: &Arc<Self>, id: SessionId, on_connect: bool) {
        let this = self.clone();
        tokio::spawn(async move {
            if on_connect && let Err(e) = this.gateway.enable_timeline(&id).await {
                this.fail(&id, e); // frames still arrive; only their traces stay empty
            }
            // SPEC-0007 CA-03: any failure means 60 Hz.
            let rate = this.gateway.refresh_rate(&id).await.ok().and_then(RefreshRate::new).unwrap_or_default();
            if let Some(p) = this.lock().get_mut(&id) {
                this.bus.publish(p.timeline.set_refresh_rate(rate));
            }
            let Some(isolate_id) = this.lock().get(&id).map(|p| p.main.id.clone()) else { return };
            let mut overlays = DebugOverlays::default();
            for o in Overlay::ALL {
                // CA-10: an extension that does not answer is not registered.
                overlays.set(o, this.gateway.overlay(&id, &isolate_id, o, None).await.ok());
            }
            if let Some(p) = this.lock().get_mut(&id) {
                p.overlays = overlays;
            }
        });
    }

    fn fail(&self, id: &SessionId, e: String) {
        if let Some(p) = self.lock().get_mut(id) {
            p.failure = Some(e);
        }
    }

    pub fn view(&self, id: &SessionId) -> PerformanceView {
        let perfs = self.lock();
        let Some(p) = perfs.get(id) else { return PerformanceView::default() };
        PerformanceView {
            frames: p.timeline.frames(),
            first_seq: p.timeline.first_seq(),
            stats: p.timeline.stats(),
            refresh_rate: p.timeline.refresh_rate(),
            paused: p.timeline.paused(),
            overlays: p.overlays,
            selected: p.selected.clone(),
            failure: p.failure.clone(),
        }
    }

    pub fn set_paused(&self, id: &SessionId, paused: bool) {
        if let Some(p) = self.lock().get_mut(id) {
            p.timeline.set_paused(paused);
        }
    }

    pub fn clear(&self, id: &SessionId) {
        if let Some(p) = self.lock().get_mut(id) {
            p.timeline.clear();
            p.selected = None;
        }
    }

    /// Fetches the timeline events of the frame's interval (SPEC-0007 CA-08).
    pub async fn select_frame(&self, id: &SessionId, number: i64) {
        let interval = {
            let mut perfs = self.lock();
            let Some(p) = perfs.get_mut(id) else { return };
            let Some(f) = p.timeline.find(number) else { return };
            let interval = (f.start_time, f.elapsed);
            p.selected = Some((number, FrameTrace::Loading));
            interval
        };
        let trace = match self.gateway.timeline(id, interval.0, interval.1).await {
            Ok(t) => FrameTrace::Ready(t),
            Err(e) => FrameTrace::Failed(e),
        };
        if let Some(p) = self.lock().get_mut(id) {
            // A newer selection wins over this answer.
            if p.selected.as_ref().is_some_and(|(n, _)| *n == number) {
                p.selected = Some((number, trace));
            }
        }
    }

    pub fn deselect(&self, id: &SessionId) {
        if let Some(p) = self.lock().get_mut(id) {
            p.selected = None;
        }
    }

    /// Switches an overlay in the app (SPEC-0007 CA-09).
    pub async fn set_overlay(&self, id: &SessionId, overlay: Overlay, enabled: bool) {
        let Some(isolate_id) = self.lock().get(id).filter(|p| p.connected).map(|p| p.main.id.clone()) else { return };
        let result = self.gateway.overlay(id, &isolate_id, overlay, Some(enabled)).await;
        let mut perfs = self.lock();
        let Some(p) = perfs.get_mut(id) else { return };
        match result {
            Ok(v) => {
                p.overlays.set(overlay, Some(v));
                p.failure = None;
            }
            Err(e) => p.failure = Some(e),
        }
    }
}

impl Perf {
    fn stop_tasks(&mut self) {
        if let Some(t) = self.frames_task.take() {
            t.abort();
        }
    }
}
