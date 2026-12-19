//! Casos de uso do CPU profiler (SPEC-0005).
use super::domain::{
    CallTree, CallTreeBuilder, CpuProfile, CpuRecording, FlameRect, Micros, ProfileFunction, RecordingState,
    SamplingPeriod,
};
use crate::contexts::bridge::public::BridgeEvent;
use crate::contexts::session::public::SessionEvent;
use crate::shared_kernel::{EventBus, IsolateRef, SessionId, as_event};
use async_trait::async_trait;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::task::{AbortHandle, JoinHandle};
use tokio::time::Instant;

/// A recording stops by itself after this long (SPEC-0005 section 7).
pub const MAX_RECORDING: Duration = Duration::from_secs(5 * 60);

/// Anticorruption port over the VM profiler (SPEC-0005 section 7).
#[async_trait]
pub trait CpuGateway: Send + Sync {
    /// Value of the VM flag `profiler`.
    async fn profiler_enabled(&self, id: &SessionId) -> Result<bool, String>;
    async fn enable_profiler(&self, id: &SessionId) -> Result<(), String>;
    /// Applies the period, clears old samples, then returns the VM time (`startedAt`).
    async fn start(&self, id: &SessionId, isolate_id: &str, period: SamplingPeriod) -> Result<Micros, String>;
    /// `getVMTimelineMicros`.
    async fn now(&self, id: &SessionId) -> Result<Micros, String>;
    async fn fetch_samples(
        &self,
        id: &SessionId,
        isolate_id: &str,
        origin: Micros,
        extent: Micros,
    ) -> Result<CpuProfile, String>;
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ProfilerFlag {
    #[default]
    Checking,
    On,
    Off,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ProfileTab {
    #[default]
    TopDown,
    BottomUp,
    Flame,
}

/// Everything derived from a profile, built once off the UI thread.
pub struct ProfileTrees {
    pub profile: CpuProfile,
    pub top_down: CallTree,
    pub bottom_up: CallTree,
    pub flame: Vec<FlameRect>,
}

impl ProfileTrees {
    fn build(profile: CpuProfile) -> Self {
        Self {
            top_down: CallTreeBuilder::top_down(&profile),
            bottom_up: CallTreeBuilder::bottom_up(&profile),
            flame: CallTreeBuilder::flame(&profile),
            profile,
        }
    }
}

#[derive(Clone)]
pub struct CpuView {
    pub flag: ProfilerFlag,
    pub state: RecordingState,
    pub period: SamplingPeriod,
    /// Time since the recording started, while it runs.
    pub elapsed: Option<Duration>,
    pub failure: Option<String>,
    pub trees: Option<Arc<ProfileTrees>>,
    pub tab: ProfileTab,
    pub search: String,
}

impl Default for CpuView {
    fn default() -> Self {
        Self {
            flag: ProfilerFlag::Checking,
            state: RecordingState::Idle,
            period: SamplingPeriod::default(),
            elapsed: None,
            failure: None,
            trees: None,
            tab: ProfileTab::default(),
            search: String::new(),
        }
    }
}

struct Cpu {
    recording: CpuRecording,
    main: IsolateRef,
    connected: bool,
    flag: ProfilerFlag,
    /// Bumped when a recording ends or is aborted: results of older work are dropped.
    generation: u64,
    since: Option<Instant>,
    auto_stop: Option<AbortHandle>,
    trees: Option<Arc<ProfileTrees>>,
    tab: ProfileTab,
    search: String,
}

/// Records and processes the CPU profile of each connected session.
pub struct CpuProfilerService {
    gateway: Arc<dyn CpuGateway>,
    bus: EventBus,
    max_recording: Duration,
    cpus: Mutex<HashMap<SessionId, Cpu>>,
}

impl CpuProfilerService {
    pub fn new(gateway: Arc<dyn CpuGateway>, bus: EventBus, max_recording: Duration) -> Arc<Self> {
        Arc::new(Self { gateway, bus, max_recording, cpus: Mutex::default() })
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<SessionId, Cpu>> {
        self.cpus.lock().expect("cpu state poisoned")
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
                        this.abort(session_id, "isolate reiniciado", Some(current))
                    }
                    Some(SessionEvent::Disconnected { session_id }) => {
                        this.abort(session_id, "sessão desconectada", None)
                    }
                    _ => {}
                }
            }
        })
    }

    pub fn stop_all(&self) {
        for c in self.lock().values_mut() {
            if let Some(t) = c.auto_stop.take() {
                t.abort();
            }
        }
    }

    fn on_connected(self: &Arc<Self>, id: &SessionId, main: &IsolateRef) {
        let mut cpus = self.lock();
        if cpus.contains_key(id) {
            return;
        }
        cpus.insert(
            id.clone(),
            Cpu {
                recording: CpuRecording::new(id.clone()),
                main: main.clone(),
                connected: true,
                flag: ProfilerFlag::Checking,
                generation: 0,
                since: None,
                auto_stop: None,
                trees: None,
                tab: ProfileTab::default(),
                search: String::new(),
            },
        );
        self.spawn_check_flag(id.clone());
    }

    /// Hot restart or disconnection: a running recording fails (SPEC-0005 CA-08).
    fn abort(self: &Arc<Self>, id: &SessionId, reason: &str, new_main: Option<&IsolateRef>) {
        let mut cpus = self.lock();
        let Some(c) = cpus.get_mut(id) else { return };
        c.connected = new_main.is_some();
        if let Some(m) = new_main {
            c.main = m.clone();
        }
        if let Some(e) = c.recording.fail(reason) {
            c.generation += 1;
            c.since = None;
            if let Some(t) = c.auto_stop.take() {
                t.abort();
            }
            self.bus.publish(e);
        }
        if new_main.is_some() {
            c.flag = ProfilerFlag::Checking;
            self.spawn_check_flag(id.clone());
        }
    }

    fn spawn_check_flag(self: &Arc<Self>, id: SessionId) {
        let this = self.clone();
        tokio::spawn(async move {
            let flag = match this.gateway.profiler_enabled(&id).await {
                Ok(true) => ProfilerFlag::On,
                _ => ProfilerFlag::Off, // a failed lookup offers the button, whose own call reports the error
            };
            if let Some(c) = this.lock().get_mut(&id) {
                c.flag = flag;
            }
        });
    }

    pub fn view(&self, id: &SessionId) -> CpuView {
        let cpus = self.lock();
        let Some(c) = cpus.get(id) else { return CpuView::default() };
        CpuView {
            flag: c.flag,
            state: c.recording.state(),
            period: c.recording.period(),
            elapsed: c.since.map(|s| s.elapsed()),
            failure: c.recording.failure().map(str::to_string),
            trees: c.trees.clone(),
            tab: c.tab,
            search: c.search.clone(),
        }
    }

    pub fn set_period(&self, id: &SessionId, period: SamplingPeriod) -> Result<(), String> {
        self.lock().get_mut(id).ok_or("Sessão desconhecida.")?.recording.set_period(period)
    }

    pub fn set_tab(&self, id: &SessionId, tab: ProfileTab) {
        if let Some(c) = self.lock().get_mut(id) {
            c.tab = tab;
        }
    }

    pub fn set_search(&self, id: &SessionId, text: &str) {
        if let Some(c) = self.lock().get_mut(id) {
            c.search = text.to_string();
        }
    }

    /// Only runs after the user's click (SPEC-0005 CA-10).
    pub async fn enable_profiler(&self, id: &SessionId) -> Result<(), String> {
        self.gateway.enable_profiler(id).await?;
        if let Some(c) = self.lock().get_mut(id) {
            c.flag = ProfilerFlag::On;
        }
        Ok(())
    }

    /// Starts a recording; the result is in the view (`state`, `failure`).
    pub fn start_recording(self: &Arc<Self>, id: &SessionId) {
        let (generation, isolate_id, period) = {
            let mut cpus = self.lock();
            let Some(c) = cpus.get_mut(id).filter(|c| c.connected && c.flag == ProfilerFlag::On) else { return };
            if c.recording.begin().is_err() {
                return;
            }
            (c.generation, c.main.id.clone(), c.recording.period())
        };
        let this = self.clone();
        let id = id.clone();
        tokio::spawn(async move {
            let started = this.gateway.start(&id, &isolate_id, period).await;
            let mut cpus = this.lock();
            let Some(c) = cpus.get_mut(&id).filter(|c| c.generation == generation) else { return };
            match started {
                Ok(at) => {
                    if let Some(e) = c.recording.mark_started(at) {
                        this.bus.publish(e);
                    }
                    c.since = Some(Instant::now());
                    let (svc, id2, max) = (this.clone(), id.clone(), this.max_recording);
                    c.auto_stop = Some(
                        tokio::spawn(async move {
                            tokio::time::sleep(max).await;
                            // Forget this task's own handle: stopping would abort it mid-way.
                            if let Some(c) = svc.lock().get_mut(&id2) {
                                c.auto_stop = None;
                            }
                            svc.stop_recording(&id2).await;
                        })
                        .abort_handle(),
                    );
                }
                Err(reason) => {
                    c.generation += 1;
                    if let Some(e) = c.recording.fail(reason) {
                        this.bus.publish(e);
                    }
                }
            }
        });
    }

    /// Stops the recording, fetches the samples and builds the trees.
    pub async fn stop_recording(self: &Arc<Self>, id: &SessionId) {
        let (generation, isolate_id, started) = {
            let mut cpus = self.lock();
            let Some(c) = cpus.get_mut(id) else { return };
            let Some(started) = c.recording.started_at().filter(|_| c.recording.state() == RecordingState::Recording)
            else {
                return; // not recording, or the start call has not finished
            };
            if let Some(t) = c.auto_stop.take() {
                t.abort();
            }
            (c.generation, c.main.id.clone(), started)
        };
        let outcome = self.fetch(id, &isolate_id, generation, started).await;
        let mut cpus = self.lock();
        let Some(c) = cpus.get_mut(id).filter(|c| c.generation == generation) else { return };
        c.generation += 1;
        c.since = None;
        match outcome {
            Ok(trees) => {
                c.trees = Some(Arc::new(trees));
                if let Some(e) = c.recording.ready() {
                    self.bus.publish(e);
                }
            }
            Err(reason) => {
                if let Some(e) = c.recording.fail(reason) {
                    self.bus.publish(e);
                }
            }
        }
    }

    async fn fetch(
        &self,
        id: &SessionId,
        isolate_id: &str,
        generation: u64,
        started: Micros,
    ) -> Result<ProfileTrees, String> {
        let stopped = self.gateway.now(id).await?;
        {
            let mut cpus = self.lock();
            let c = cpus.get_mut(id).filter(|c| c.generation == generation).ok_or("Gravação interrompida.")?;
            self.bus.publish(c.recording.stop(stopped)?);
        }
        let profile = self.gateway.fetch_samples(id, isolate_id, started, stopped - started).await?;
        // 100 000 samples must not stall the UI or the runtime workers (SPEC-0005 section 9).
        tokio::task::spawn_blocking(move || ProfileTrees::build(profile)).await.map_err(|e| e.to_string())
    }

    /// Publishes `SourceLocationRequested` when the function has a location.
    pub fn open_function(&self, id: &SessionId, f: &ProfileFunction) {
        if let Some(location) = &f.location {
            self.bus
                .publish(BridgeEvent::SourceLocationRequested { session_id: id.clone(), location: location.clone() });
        }
    }
}
