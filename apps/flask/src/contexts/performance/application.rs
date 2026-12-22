//! Casos de uso de performance de frames (SPEC-0007) e rastreamento aprimorado (SPEC-0010).
use super::domain::{
    CostliestBuild, DebugOverlays, EnhancedTracing, FrameStats, FrameTimeline, FrameTiming, Micros, Overlay,
    PerformanceEvent, RebuildRow, RebuildStats, RebuiltWidgets, RefreshRate, SLOWEST_FRAMES, TimelineTrace,
    TracingOption, costliest_build,
};
use crate::contexts::bridge::public::BridgeEvent;
use crate::contexts::inspector::public::InspectorEvent;
use crate::contexts::session::public::{BuildMode, SessionEvent};
use crate::shared_kernel::{EventBus, ExportFile, IsolateRef, SessionId, SourceLocation, as_event};
use async_trait::async_trait;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tokio::sync::mpsc;
use tokio::task::{AbortHandle, JoinHandle};

/// What the app publishes on the `Extension` stream that this context reads.
#[derive(Clone, Debug, PartialEq)]
pub enum FlutterEvent {
    Frame(FrameTiming),
    Rebuilds(RebuiltWidgets),
}

/// A boolean service extension of the app.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Toggle {
    Overlay(Overlay),
    Tracing(TracingOption),
    /// `trackRebuildDirtyWidgets`: makes the app publish `Flutter.RebuiltWidgets` (debug only).
    TrackRebuilds,
}

/// Anticorruption port over the VM Service calls of SPEC-0007 and SPEC-0010 section 7.
#[async_trait]
pub trait PerformanceGateway: Send + Sync {
    /// Listens to `Flutter.Frame` and `Flutter.RebuiltWidgets` on the `Extension` stream;
    /// the receiver ends with the connection.
    async fn watch_events(&self, id: &SessionId) -> Result<mpsc::UnboundedReceiver<FlutterEvent>, String>;
    /// `fps` of the first view.
    async fn refresh_rate(&self, id: &SessionId) -> Result<f64, String>;
    /// `setVMTimelineFlags`, so frames have timeline events.
    async fn enable_timeline(&self, id: &SessionId) -> Result<(), String>;
    async fn timeline(&self, id: &SessionId, origin: Micros, extent: Micros) -> Result<TimelineTrace, String>;
    /// The interval's timeline as Chrome trace JSON bytes (`{"traceEvents": [...]}`).
    async fn timeline_export(&self, id: &SessionId, origin: Micros, extent: Micros) -> Result<Vec<u8>, String>;
    /// Calls the extension; `None` reads the state without changing it. Returns the state after the call.
    async fn toggle(
        &self,
        id: &SessionId,
        isolate_id: &str,
        extension: Toggle,
        enabled: Option<bool>,
    ) -> Result<bool, String>;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExportStatus {
    Running,
    Done(PathBuf),
    Failed(String),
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
    pub tracing: EnhancedTracing,
    /// Rebuild counting on, in the app.
    pub rebuilds_enabled: bool,
    pub rebuilds: Vec<RebuildRow>,
    pub export: Option<ExportStatus>,
    pub selected: Option<(i64, FrameTrace)>,
    pub failure: Option<String>,
    /// Frames mais lentos, worst first, with the costliest build once known (SPEC-0031).
    pub slowest: Vec<(FrameTiming, Option<CostliestBuild>)>,
}

struct Perf {
    timeline: FrameTimeline,
    main: IsolateRef,
    connected: bool,
    debug: bool,
    overlays: DebugOverlays,
    tracing: EnhancedTracing,
    rebuilds: RebuildStats,
    export: Option<ExportStatus>,
    selected: Option<(i64, FrameTrace)>,
    failure: Option<String>,
    frames_task: Option<AbortHandle>,
    /// Costliest build per ranked frame number: `None` while its timeline loads or when it has none.
    builds: HashMap<i64, Option<CostliestBuild>>,
}

/// Rebuild totals by creation location, for other contexts (SPEC-0033).
pub trait RebuildCounts: Send + Sync {
    /// Total since the last reset; `None` while counting is off.
    fn rebuild_count(&self, id: &SessionId, location: &SourceLocation) -> Option<u64>;
}

/// Records the frames of each connected session and drives the overlays.
// shortcut: state of ended sessions stays until exit (at most ~200 KB of frames each); drop it
// when Session publishes an eviction event.
pub struct PerformanceService {
    gateway: Arc<dyn PerformanceGateway>,
    file: Arc<dyn ExportFile>,
    bus: EventBus,
    perfs: Mutex<HashMap<SessionId, Perf>>,
}

impl PerformanceService {
    pub fn new(gateway: Arc<dyn PerformanceGateway>, file: Arc<dyn ExportFile>, bus: EventBus) -> Arc<Self> {
        Arc::new(Self { gateway, file, bus, perfs: Mutex::default() })
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<SessionId, Perf>> {
        self.perfs.lock().expect("performance state poisoned")
    }

    pub fn start(self: &Arc<Self>) -> JoinHandle<()> {
        let this = self.clone();
        let mut sub = self.bus.subscribe();
        tokio::spawn(async move {
            while let Some(ev) = sub.next().await {
                // SPEC-0033: the inspector asks; this context stays the only one calling the extensions.
                match as_event::<InspectorEvent>(&ev) {
                    Some(InspectorEvent::OverlayToggleRequested { session_id, overlay, on }) => {
                        let (this, id, overlay, on) = (this.clone(), session_id.clone(), *overlay, *on);
                        tokio::spawn(async move { this.set_overlay(&id, overlay, on).await });
                    }
                    Some(InspectorEvent::RebuildCountingToggleRequested { session_id, on }) => {
                        let (this, id, on) = (this.clone(), session_id.clone(), *on);
                        tokio::spawn(async move { this.set_rebuild_counting(&id, on).await });
                    }
                    _ => {}
                }
                match as_event::<SessionEvent>(&ev) {
                    Some(SessionEvent::Connected { session_id, main_isolate, build_mode }) => {
                        this.on_connected(session_id, main_isolate, *build_mode == BuildMode::Debug)
                    }
                    Some(SessionEvent::MainIsolateChanged { session_id, current, .. }) => {
                        if let Some(p) = this.lock().get_mut(session_id) {
                            p.main = current.clone();
                        }
                        this.spawn_probe(session_id.clone(), false);
                    }
                    // SPEC-0019: switches read before the extensions existed are re-read.
                    Some(SessionEvent::BuildModeChanged { session_id, build_mode: BuildMode::Debug }) => {
                        if let Some(p) = this.lock().get_mut(session_id) {
                            p.debug = true;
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

    fn on_connected(self: &Arc<Self>, id: &SessionId, main: &IsolateRef, debug: bool) {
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
                    debug,
                    overlays: DebugOverlays::default(),
                    tracing: EnhancedTracing::default(),
                    rebuilds: RebuildStats::default(),
                    export: None,
                    selected: None,
                    failure: None,
                    frames_task: None,
                    builds: HashMap::new(),
                },
            );
        }
        self.spawn_frames(id.clone());
        self.spawn_probe(id.clone(), true);
    }

    fn spawn_frames(self: &Arc<Self>, id: SessionId) {
        let (this, key) = (self.clone(), id.clone());
        let task = tokio::spawn(async move {
            let rx = this.gateway.watch_events(&key).await;
            let mut rx = match rx {
                Ok(rx) => rx,
                Err(e) => return this.fail(&key, e),
            };
            while let Some(event) = rx.recv().await {
                let published = this.lock().get_mut(&key).and_then(|p| match event {
                    FlutterEvent::Frame(frame) => p.timeline.record(frame),
                    // Recorded whatever `enabled` says: the app sends the first event, the only one with
                    // every location, before it answers the call that switches counting on.
                    FlutterEvent::Rebuilds(r) => Some(p.rebuilds.record(&key, r)),
                });
                if let Some(e) = published {
                    if matches!(e, PerformanceEvent::FrameRecorded { .. }) {
                        this.look_up_builds(&key);
                    }
                    this.bus.publish(e);
                }
            }
        });
        if let Some(p) = self.lock().get_mut(&id) {
            p.frames_task = Some(task.abort_handle());
        }
    }

    /// Timeline flags (only on connect), refresh rate and the initial state of every switch.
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
            let Some((isolate_id, debug)) = this.lock().get(&id).map(|p| (p.main.id.clone(), p.debug)) else { return };
            let read = |t: Toggle| {
                let (this, id, isolate_id) = (this.clone(), id.clone(), isolate_id.clone());
                // SPEC-0007 CA-10: an extension that does not answer is not registered.
                async move { this.gateway.toggle(&id, &isolate_id, t, None).await.ok() }
            };
            let mut tracing = EnhancedTracing::default();
            for o in TracingOption::ALL {
                tracing.set(o, read(Toggle::Tracing(o)).await);
            }
            let mut overlays = DebugOverlays::default();
            for o in Overlay::ALL.into_iter().filter(|o| *o != Overlay::WidgetBuildCounts) {
                overlays.set(o, read(Toggle::Overlay(o)).await);
            }
            // SPEC-0010 CA-10: rebuild tracking exists only in debug.
            let tracking = if debug { read(Toggle::TrackRebuilds).await } else { None };
            let changes = this.lock().get_mut(&id).map(|p| {
                let before = p.switches();
                p.tracing = tracing;
                p.overlays = overlays;
                p.sync_build_counts();
                p.rebuilds.enabled = tracking == Some(true);
                p.changes_since(&id, before)
            });
            for e in changes.into_iter().flatten() {
                this.bus.publish(e);
            }
        });
    }

    /// With widget build tracing on, fetches once the timeline of each newly ranked frame and keeps
    /// its costliest build while the frame is retained (SPEC-0031 section 6).
    fn look_up_builds(self: &Arc<Self>, id: &SessionId) {
        let wanted = {
            let mut perfs = self.lock();
            let Some(p) = perfs.get_mut(id) else { return };
            let timeline = &p.timeline;
            p.builds.retain(|n, _| timeline.find(*n).is_some());
            if p.tracing.widget_builds != Some(true) && p.tracing.user_widget_builds != Some(true) {
                return;
            }
            let new: Vec<FrameTiming> =
                timeline.slowest(SLOWEST_FRAMES).into_iter().filter(|f| !p.builds.contains_key(&f.number)).collect();
            for f in &new {
                p.builds.insert(f.number, None);
            }
            new
        };
        for f in wanted {
            let (this, id) = (self.clone(), id.clone());
            tokio::spawn(async move {
                let found = this.gateway.timeline(&id, f.start_time, f.elapsed).await.ok();
                if let Some(slot) = this.lock().get_mut(&id).and_then(|p| p.builds.get_mut(&f.number)) {
                    *slot = found.as_ref().and_then(costliest_build);
                }
            });
        }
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
            tracing: p.tracing,
            rebuilds_enabled: p.rebuilds.enabled,
            rebuilds: p.rebuilds.rows(),
            export: p.export.clone(),
            selected: p.selected.clone(),
            failure: p.failure.clone(),
            slowest: p
                .timeline
                .slowest(SLOWEST_FRAMES)
                .into_iter()
                .map(|f| {
                    let build = p.builds.get(&f.number).cloned().flatten();
                    (f, build)
                })
                .collect(),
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
            p.builds.clear();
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

    fn connected_isolate(&self, id: &SessionId) -> Option<String> {
        self.lock().get(id).filter(|p| p.connected).map(|p| p.main.id.clone())
    }

    /// Calls the extension and keeps its answer; `None` when the call failed (the failure is shown).
    async fn call_toggle(&self, id: &SessionId, isolate_id: &str, t: Toggle, enabled: bool) -> Option<bool> {
        let result = self.gateway.toggle(id, isolate_id, t, Some(enabled)).await;
        let mut perfs = self.lock();
        let p = perfs.get_mut(id)?;
        match result {
            Ok(v) => {
                let before = p.switches();
                match t {
                    Toggle::Overlay(o) => p.overlays.set(o, Some(v)),
                    Toggle::Tracing(o) => p.tracing.set(o, Some(v)),
                    Toggle::TrackRebuilds => p.rebuilds.enabled = v,
                }
                p.sync_build_counts();
                p.failure = None;
                for e in p.changes_since(id, before) {
                    self.bus.publish(e);
                }
                Some(v)
            }
            Err(e) => {
                p.failure = Some(e);
                None
            }
        }
    }

    /// Switches an overlay in the app (SPEC-0007 CA-09).
    pub async fn set_overlay(&self, id: &SessionId, overlay: Overlay, enabled: bool) {
        // The build counts overlay is the widget builds option of enhanced tracing: same extension.
        if overlay == Overlay::WidgetBuildCounts {
            return self.set_tracing(id, TracingOption::WidgetBuilds, enabled).await;
        }
        let Some(isolate_id) = self.connected_isolate(id) else { return };
        self.call_toggle(id, &isolate_id, Toggle::Overlay(overlay), enabled).await;
    }

    /// Switches an enhanced tracing option, keeping the two build options exclusive (SPEC-0010 CA-01, CA-02).
    pub async fn set_tracing(&self, id: &SessionId, option: TracingOption, enabled: bool) {
        let Some(isolate_id) = self.connected_isolate(id) else { return };
        let Some(calls) = self.lock().get(id).map(|p| p.tracing.switch(option, enabled)) else { return };
        for (o, on) in calls {
            if self.call_toggle(id, &isolate_id, Toggle::Tracing(o), on).await.is_none() {
                return; // never leave both build options on
            }
        }
    }

    /// Switches rebuild counting in the app; off keeps the numbers. Debug only (SPEC-0010 CA-10).
    pub async fn set_rebuild_counting(&self, id: &SessionId, enabled: bool) {
        let Some(isolate_id) = self.lock().get(id).filter(|p| p.connected && p.debug).map(|p| p.main.id.clone()) else {
            return;
        };
        self.call_toggle(id, &isolate_id, Toggle::TrackRebuilds, enabled).await;
    }

    pub fn reset_rebuilds(&self, id: &SessionId) {
        let event = self.lock().get_mut(id).map(|p| p.rebuilds.reset(id));
        if let Some(e) = event {
            self.bus.publish(e);
        }
    }

    /// Publishes `SourceLocationRequested` for a row whose location is known.
    pub fn open_rebuild_location(&self, id: &SessionId, location_id: i64) {
        let location = self.lock().get(id).and_then(|p| p.rebuilds.location(location_id)).map(|l| l.location.clone());
        if let Some(location) = location {
            self.bus.publish(BridgeEvent::SourceLocationRequested { session_id: id.clone(), location });
        }
    }

    /// Writes the timeline of the retained frames to `path` (SPEC-0010 CA-08, CA-09).
    pub async fn export_timeline(&self, id: &SessionId, path: PathBuf) {
        let Some(range) = self.lock().get_mut(id).and_then(|p| {
            let range = p.timeline.export_range()?;
            p.export = Some(ExportStatus::Running);
            Some(range)
        }) else {
            return;
        };
        let result = match self.gateway.timeline_export(id, range.0, range.1).await {
            Ok(bytes) => {
                let (file, to) = (self.file.clone(), path.clone());
                // Off the runtime workers: thousands of frames make a big file.
                tokio::task::spawn_blocking(move || file.write(&to, &bytes))
                    .await
                    .unwrap_or_else(|e| Err(e.to_string()))
            }
            Err(e) => Err(e),
        };
        if let Some(p) = self.lock().get_mut(id) {
            p.export = Some(match result {
                Ok(()) => ExportStatus::Done(path),
                Err(e) => ExportStatus::Failed(e),
            });
        }
    }
}

impl RebuildCounts for PerformanceService {
    fn rebuild_count(&self, id: &SessionId, location: &SourceLocation) -> Option<u64> {
        let perfs = self.lock();
        let p = perfs.get(id).filter(|p| p.rebuilds.enabled)?;
        Some(p.rebuilds.total_at(location))
    }
}

impl Perf {
    fn switches(&self) -> (DebugOverlays, bool) {
        (self.overlays, self.rebuilds.enabled)
    }

    /// `OverlayChanged` and `RebuildCountingChanged` for what differs from `before` (SPEC-0033).
    fn changes_since(&self, id: &SessionId, (overlays, counting): (DebugOverlays, bool)) -> Vec<PerformanceEvent> {
        let mut events: Vec<PerformanceEvent> = Overlay::ALL
            .into_iter()
            .filter_map(|o| {
                let on = self.overlays.get(o).filter(|now| overlays.get(o) != Some(*now))?;
                Some(PerformanceEvent::OverlayChanged { session_id: id.clone(), overlay: o, on })
            })
            .collect();
        if counting != self.rebuilds.enabled {
            events.push(PerformanceEvent::RebuildCountingChanged { session_id: id.clone(), on: self.rebuilds.enabled });
        }
        events
    }

    /// The build counts overlay mirrors the widget builds option.
    fn sync_build_counts(&mut self) {
        self.overlays.widget_build_counts = self.tracing.widget_builds;
    }

    fn stop_tasks(&mut self) {
        if let Some(t) = self.frames_task.take() {
            t.abort();
        }
    }
}
