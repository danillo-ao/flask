//! Casos de uso do call stack (SPEC-0017): registrar pausas e retomadas, buscar o stack,
//! expandir variáveis e abrir um frame no editor. Nunca pausa, retoma nem avança o app.
use super::domain::{CallStack, PauseReason, PausedIsolate, PausedIsolates, Variable};
use crate::contexts::bridge::public::BridgeEvent;
use crate::contexts::session::public::SessionEvent;
use crate::shared_kernel::{EventBus, IsolateRef, SessionId, SourceLocation, as_event};
use async_trait::async_trait;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

/// Page size of a variable expansion (SPEC-0017 section 7).
pub const PAGE: usize = 100;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DebugSignal {
    Paused { isolate: IsolateRef, reason: PauseReason, exception: Option<Variable> },
    Resumed { isolate_id: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StackError {
    /// "isolate must be paused" (code 106): the resume already happened.
    NotPaused,
    Failed(String),
}

/// One page of an object's fields or elements; `total` is the length of a list or map.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ObjectPage {
    pub children: Vec<Variable>,
    pub total: Option<usize>,
}

/// Anticorruption port over the `Debug` stream, `getStack` and `getObject`.
#[async_trait]
pub trait CallStackGateway: Send + Sync {
    /// Pauses and resumes of the session, starting with the isolates already paused (CA-08).
    fn watch(&self, id: &SessionId) -> mpsc::UnboundedReceiver<DebugSignal>;
    async fn stack(&self, id: &SessionId, isolate_id: &str) -> Result<CallStack, StackError>;
    async fn expand(
        &self,
        id: &SessionId,
        isolate_id: &str,
        object_id: &str,
        offset: usize,
    ) -> Result<ObjectPage, String>;
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Expansion {
    pub page: ObjectPage,
    pub loading: bool,
    pub failure: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct CallStackView {
    pub paused: Vec<PausedIsolate>,
    pub selected: Option<(String, usize)>,
}

#[derive(Default)]
struct Session {
    paused: PausedIsolates,
    expansions: HashMap<(String, String), Expansion>,
    watching: Option<JoinHandle<()>>,
}

pub struct CallStackService {
    gateway: Arc<dyn CallStackGateway>,
    bus: EventBus,
    sessions: Mutex<HashMap<SessionId, Session>>,
}

impl CallStackService {
    pub fn new(gateway: Arc<dyn CallStackGateway>, bus: EventBus) -> Arc<Self> {
        Arc::new(Self { gateway, bus, sessions: Mutex::default() })
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<SessionId, Session>> {
        self.sessions.lock().expect("call stack state poisoned")
    }

    pub fn start(self: &Arc<Self>) -> JoinHandle<()> {
        let this = self.clone();
        let mut sub = self.bus.subscribe();
        tokio::spawn(async move {
            while let Some(ev) = sub.next().await {
                match as_event::<SessionEvent>(&ev) {
                    Some(SessionEvent::Connected { session_id, .. }) => this.on_connected(session_id),
                    Some(SessionEvent::IsolateExited { session_id, isolate }) => this.resumed(session_id, &isolate.id),
                    Some(SessionEvent::Disconnected { session_id }) => this.on_disconnected(session_id),
                    _ => {}
                }
            }
        })
    }

    pub fn stop(&self) {
        for s in self.lock().values_mut() {
            if let Some(t) = s.watching.take() {
                t.abort();
            }
        }
    }

    fn on_connected(self: &Arc<Self>, id: &SessionId) {
        let mut signals = self.gateway.watch(id);
        let (this, sid) = (self.clone(), id.clone());
        let task = tokio::spawn(async move {
            while let Some(signal) = signals.recv().await {
                match signal {
                    DebugSignal::Paused { isolate, reason, exception } => this.paused(&sid, isolate, reason, exception),
                    DebugSignal::Resumed { isolate_id } => this.resumed(&sid, &isolate_id),
                }
            }
        });
        let mut sessions = self.lock();
        let s = sessions.entry(id.clone()).or_default();
        if let Some(old) = s.watching.replace(task) {
            old.abort();
        }
        s.paused = PausedIsolates::new(id.clone());
        s.expansions.clear();
    }

    fn on_disconnected(&self, id: &SessionId) {
        let events = {
            let mut sessions = self.lock();
            let Some(s) = sessions.get_mut(id) else { return };
            if let Some(t) = s.watching.take() {
                t.abort();
            }
            s.expansions.clear();
            s.paused.clear()
        };
        for e in events {
            self.bus.publish(e);
        }
    }

    fn paused(self: &Arc<Self>, id: &SessionId, isolate: IsolateRef, reason: PauseReason, exception: Option<Variable>) {
        let isolate_id = isolate.id.clone();
        let registered = self.lock().get_mut(id).and_then(|s| s.paused.pause(isolate, reason, exception));
        let Some((generation, event)) = registered else { return };
        self.bus.publish(event);
        let (this, sid) = (self.clone(), id.clone());
        tokio::spawn(async move {
            let result = this.gateway.stack(&sid, &isolate_id).await;
            let event = {
                let mut sessions = this.lock();
                let Some(s) = sessions.get_mut(&sid) else { return };
                match result {
                    Ok(stack) => s.paused.stack_loaded(&isolate_id, generation, stack),
                    Err(StackError::NotPaused) => s.paused.resume(&isolate_id), // CA-05
                    Err(StackError::Failed(e)) => {
                        s.paused.stack_failed(&isolate_id, generation, e);
                        None
                    }
                }
            };
            if let Some(e) = event {
                this.bus.publish(e);
            }
        });
    }

    fn resumed(&self, id: &SessionId, isolate_id: &str) {
        let event = self.lock().get_mut(id).and_then(|s| {
            s.expansions.retain(|(i, _), _| i != isolate_id);
            s.paused.resume(isolate_id)
        });
        if let Some(e) = event {
            self.bus.publish(e);
        }
    }

    pub fn view(&self, id: &SessionId) -> CallStackView {
        let sessions = self.lock();
        let Some(s) = sessions.get(id) else { return CallStackView::default() };
        CallStackView {
            paused: s.paused.paused().to_vec(),
            selected: s.paused.selected().map(|(i, f)| (i.to_string(), f)),
        }
    }

    pub fn select(&self, id: &SessionId, isolate_id: &str, frame: usize) {
        if let Some(s) = self.lock().get_mut(id) {
            s.paused.select(isolate_id, frame);
        }
    }

    pub fn expansion(&self, id: &SessionId, isolate_id: &str, object_id: &str) -> Option<Expansion> {
        self.lock().get(id)?.expansions.get(&(isolate_id.to_string(), object_id.to_string())).cloned()
    }

    /// First page of an object, once (CA-07: `offset: 0, count: 100`).
    pub fn expand(self: &Arc<Self>, id: &SessionId, isolate_id: &str, object_id: &str) {
        self.load(id, isolate_id, object_id, false);
    }

    /// The next page of a list or map.
    pub fn load_more(self: &Arc<Self>, id: &SessionId, isolate_id: &str, object_id: &str) {
        self.load(id, isolate_id, object_id, true);
    }

    fn load(self: &Arc<Self>, id: &SessionId, isolate_id: &str, object_id: &str, more: bool) {
        let key = (isolate_id.to_string(), object_id.to_string());
        let offset = {
            let mut sessions = self.lock();
            let Some(s) = sessions.get_mut(id) else { return };
            if !s.paused.is_paused(isolate_id) {
                return;
            }
            let e = s.expansions.entry(key.clone()).or_default();
            let started = e.loading || !e.page.children.is_empty() || e.failure.is_some();
            if e.loading || (started && !more) {
                return;
            }
            (e.loading, e.failure) = (true, None);
            e.page.children.len()
        };
        let (this, sid) = (self.clone(), id.clone());
        tokio::spawn(async move {
            let result = this.gateway.expand(&sid, &key.0, &key.1, offset).await;
            let mut sessions = this.lock();
            let Some(e) = sessions.get_mut(&sid).and_then(|s| s.expansions.get_mut(&key)) else { return };
            e.loading = false;
            match result {
                Ok(page) => {
                    e.page.children.extend(page.children);
                    e.page.total = page.total;
                }
                Err(err) => e.failure = Some(err),
            }
        });
    }

    /// CA-11: double click on a frame with a location.
    pub fn open_in_editor(&self, id: &SessionId, location: SourceLocation) {
        self.bus.publish(BridgeEvent::SourceLocationRequested { session_id: id.clone(), location });
    }
}
