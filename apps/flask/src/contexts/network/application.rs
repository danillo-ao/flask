//! Casos de uso do inspetor de network (SPEC-0004).
use super::domain::{HttpRecord, HttpTransaction, Micros, NetworkCapture, TransactionStatus};
use crate::contexts::session::public::SessionEvent;
use crate::shared_kernel::{EventBus, IsolateRef, SessionId, as_event};
use async_trait::async_trait;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::task::{AbortHandle, JoinHandle};

pub const POLL_INTERVAL: Duration = Duration::from_secs(1);

pub struct HttpProfileUpdate {
    /// Transactions new or changed since the requested moment.
    pub records: Vec<HttpRecord>,
    /// VM time of this answer: the `since` of the next fetch.
    pub timestamp: Micros,
}

/// Anticorruption port over the `dart:io` service extensions (SPEC-0004
/// section 7). Every method fails when the call fails.
#[async_trait]
pub trait NetworkGateway: Send + Sync {
    /// Whether `ext.dart.io.getHttpProfile` is registered on the isolate.
    async fn is_available(&self, id: &SessionId, isolate_id: &str) -> Result<bool, String>;
    async fn enable_profiling(&self, id: &SessionId, isolate_id: &str) -> Result<(), String>;
    async fn fetch_updates(&self, id: &SessionId, isolate_id: &str, since: Micros)
    -> Result<HttpProfileUpdate, String>;
    /// Headers, bodies and phases of one transaction; `None` if the app no longer has it.
    async fn fetch_detail(&self, id: &SessionId, isolate_id: &str, http_id: &str)
    -> Result<Option<HttpRecord>, String>;
    async fn clear_profile(&self, id: &SessionId, isolate_id: &str) -> Result<(), String>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StatusClass {
    S2xx,
    S3xx,
    S4xx,
    S5xx,
    Failed,
}

impl StatusClass {
    pub const ALL: [StatusClass; 5] = [Self::S2xx, Self::S3xx, Self::S4xx, Self::S5xx, Self::Failed];

    pub fn label(self) -> &'static str {
        match self {
            Self::S2xx => "2xx",
            Self::S3xx => "3xx",
            Self::S4xx => "4xx",
            Self::S5xx => "5xx",
            Self::Failed => "falhou",
        }
    }

    pub fn of(t: &HttpTransaction) -> Option<Self> {
        if t.status == TransactionStatus::Failed {
            return Some(Self::Failed);
        }
        match t.status_code? {
            200..=299 => Some(Self::S2xx),
            300..=399 => Some(Self::S3xx),
            400..=499 => Some(Self::S4xx),
            500..=599 => Some(Self::S5xx),
            _ => None,
        }
    }
}

/// Table filters; an empty set means "all".
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NetworkFilter {
    /// Case-insensitive substring of the URL.
    pub text: String,
    pub methods: HashSet<String>,
    pub status_classes: HashSet<StatusClass>,
}

impl NetworkFilter {
    pub fn matches(&self, t: &HttpTransaction) -> bool {
        if !self.text.is_empty() && !t.uri.to_lowercase().contains(&self.text.to_lowercase()) {
            return false;
        }
        if !self.methods.is_empty() && !self.methods.contains(&t.method.to_uppercase()) {
            return false;
        }
        self.status_classes.is_empty() || StatusClass::of(t).is_some_and(|c| self.status_classes.contains(&c))
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NetworkAvailability {
    #[default]
    Checking,
    Available,
    Unavailable,
}

#[derive(Clone, Default)]
pub struct NetworkView {
    /// Transactions that pass the filter, oldest first.
    pub transactions: Vec<Arc<HttpTransaction>>,
    pub total_count: usize,
    pub recording: bool,
    pub availability: NetworkAvailability,
    pub filter: NetworkFilter,
    pub selected: Option<Arc<HttpTransaction>>,
}

struct Net {
    capture: NetworkCapture,
    main: IsolateRef,
    /// Bumped by every hot restart: VM transaction ids restart with the isolate.
    epoch: u32,
    availability: NetworkAvailability,
    filter: NetworkFilter,
    selected_key: Option<String>,
    timer: Option<AbortHandle>,
    polling: bool,
    connected: bool,
}

type Nets = Mutex<HashMap<SessionId, Net>>;

/// Captures the HTTP transactions of each connected session.
// shortcut: captures of ended sessions stay until exit (2 000 transactions
// each); drop them when Session publishes an eviction event.
pub struct NetworkService {
    gateway: Arc<dyn NetworkGateway>,
    bus: EventBus,
    poll_interval: Duration,
    nets: Nets,
}

impl NetworkService {
    pub fn new(gateway: Arc<dyn NetworkGateway>, bus: EventBus, poll_interval: Duration) -> Arc<Self> {
        Arc::new(Self { gateway, bus, poll_interval, nets: Mutex::default() })
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<SessionId, Net>> {
        self.nets.lock().expect("network state poisoned")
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
                        this.on_main_changed(session_id, current)
                    }
                    Some(SessionEvent::Disconnected { session_id }) => {
                        if let Some(n) = this.lock().get_mut(session_id) {
                            n.connected = false;
                            if let Some(t) = n.timer.take() {
                                t.abort();
                            }
                        }
                    }
                    _ => {}
                }
            }
        })
    }

    pub fn stop(&self) {
        for n in self.lock().values_mut() {
            if let Some(t) = n.timer.take() {
                t.abort();
            }
        }
    }

    fn publish(&self, e: Option<super::domain::NetworkEvent>) {
        if let Some(e) = e {
            self.bus.publish(e);
        }
    }

    fn on_connected(self: &Arc<Self>, id: &SessionId, main: &IsolateRef) {
        let mut nets = self.lock();
        if nets.contains_key(id) {
            return;
        }
        let mut capture = NetworkCapture::new(id.clone());
        self.publish(capture.start());
        nets.insert(
            id.clone(),
            Net {
                capture,
                main: main.clone(),
                epoch: 0,
                availability: NetworkAvailability::Checking,
                filter: NetworkFilter::default(),
                selected_key: None,
                timer: None,
                polling: false,
                connected: true,
            },
        );
        self.spawn_set_up(id.clone(), main.id.clone());
    }

    // A hot restart replaces the main isolate; the profiler of the new one
    // starts off. Old transactions stay (SPEC-0004 CA-09).
    fn on_main_changed(self: &Arc<Self>, id: &SessionId, current: &IsolateRef) {
        let mut nets = self.lock();
        let Some(n) = nets.get_mut(id).filter(|n| n.connected) else { return };
        n.epoch += 1;
        n.main = current.clone();
        n.availability = NetworkAvailability::Checking;
        n.capture.mark_updated(0);
        if let Some(t) = n.timer.take() {
            t.abort();
        }
        self.spawn_set_up(id.clone(), current.id.clone());
    }

    fn spawn_set_up(self: &Arc<Self>, id: SessionId, isolate_id: String) {
        let this = self.clone();
        tokio::spawn(async move { this.set_up(id, isolate_id).await });
    }

    async fn set_up(self: Arc<Self>, id: SessionId, isolate_id: String) {
        let available = match self.gateway.is_available(&id, &isolate_id).await {
            Ok(true) => self.gateway.enable_profiling(&id, &isolate_id).await.is_ok(),
            _ => false, // stays unavailable
        };
        let mut nets = self.lock();
        let Some(n) = nets.get_mut(&id).filter(|n| n.main.id == isolate_id) else { return }; // superseded by a newer restart
        n.availability = if available { NetworkAvailability::Available } else { NetworkAvailability::Unavailable };
        self.schedule(&id, n, Duration::ZERO);
    }

    // One chain at a time: the next cycle starts only after the previous ended
    // (SPEC-0004 CA-11).
    fn schedule(self: &Arc<Self>, id: &SessionId, n: &mut Net, delay: Duration) {
        if n.timer.is_some()
            || n.polling
            || !n.connected
            || !n.capture.recording()
            || n.availability != NetworkAvailability::Available
        {
            return;
        }
        let (this, id) = (self.clone(), id.clone());
        n.timer = Some(
            tokio::spawn(async move {
                tokio::time::sleep(delay).await;
                this.poll(id).await;
            })
            .abort_handle(),
        );
    }

    async fn poll(self: Arc<Self>, id: SessionId) {
        let (epoch, isolate_id, since) = {
            let mut nets = self.lock();
            let Some(n) = nets.get_mut(&id) else { return };
            n.timer = None;
            n.polling = true;
            (n.epoch, n.main.id.clone(), n.capture.last_update())
        };
        let update = self.gateway.fetch_updates(&id, &isolate_id, since).await; // a failure is transient: next cycle retries
        let mut nets = self.lock();
        let Some(n) = nets.get_mut(&id) else { return };
        if let Ok(update) = update {
            for r in &update.records {
                let e = n.capture.upsert(epoch, r, false);
                self.bus.publish(e);
            }
            if n.epoch == epoch {
                n.capture.mark_updated(update.timestamp);
            }
        }
        n.polling = false;
        let interval = self.poll_interval;
        self.schedule(&id, n, interval);
    }

    pub fn view(&self, id: &SessionId) -> NetworkView {
        let nets = self.lock();
        let Some(n) = nets.get(id) else { return NetworkView::default() };
        NetworkView {
            transactions: n.capture.transactions().iter().filter(|t| n.filter.matches(t)).cloned().collect(),
            total_count: n.capture.len(),
            recording: n.capture.recording(),
            availability: n.availability,
            filter: n.filter.clone(),
            selected: n.selected_key.as_deref().and_then(|k| n.capture.get(k)).cloned(),
        }
    }

    pub fn set_filter(&self, id: &SessionId, filter: NetworkFilter) {
        if let Some(n) = self.lock().get_mut(id) {
            n.filter = filter;
        }
    }

    /// Pausing stops the polling but leaves the app's profiler on.
    pub fn set_recording(self: &Arc<Self>, id: &SessionId, recording: bool) {
        let mut nets = self.lock();
        let Some(n) = nets.get_mut(id) else { return };
        if recording {
            self.publish(n.capture.start());
            self.schedule(id, n, Duration::ZERO);
        } else {
            self.publish(n.capture.pause());
            if let Some(t) = n.timer.take() {
                t.abort();
            }
        }
    }

    /// Clears the capture and the app's profile.
    pub async fn clear(&self, id: &SessionId) {
        let isolate_id = {
            let mut nets = self.lock();
            let Some(n) = nets.get_mut(id) else { return };
            self.bus.publish(n.capture.clear());
            n.selected_key = None;
            n.main.id.clone()
        };
        let _ = self.gateway.clear_profile(id, &isolate_id).await; // the app may be gone; the capture is already clear
    }

    /// Selects a transaction and loads its detail if not loaded yet.
    pub async fn select(&self, id: &SessionId, key: Option<String>) {
        let (isolate_id, t) = {
            let mut nets = self.lock();
            let Some(n) = nets.get_mut(id) else { return };
            n.selected_key.clone_from(&key);
            let t = key.as_deref().and_then(|k| n.capture.get(k)).cloned();
            (n.main.id.clone(), t)
        };
        let Some(t) = t else { return };
        {
            let nets = self.lock();
            // A transaction of an earlier isolate cannot be asked about any more.
            if t.detail_loaded || nets.get(id).is_none_or(|n| t.epoch != n.epoch) {
                return;
            }
        }
        // A failure keeps the summary; selecting again retries.
        let Ok(Some(record)) = self.gateway.fetch_detail(id, &isolate_id, &t.id).await else { return };
        if let Some(n) = self.lock().get_mut(id) {
            let e = n.capture.upsert(t.epoch, &record, true);
            self.bus.publish(e);
        }
    }
}
