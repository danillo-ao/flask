//! Casos de uso da auditoria de acessibilidade (SPEC-0012).
use super::domain::{A11yIssue, AccessibilityAudit, SemanticsTree, min_tap_target, parse_semantics_dump};
use crate::contexts::session::public::{BuildMode, SessionEvent};
use crate::shared_kernel::{Clock, EventBus, IsolateRef, SessionId, as_event};
use async_trait::async_trait;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use tokio::task::JoinHandle;

/// Anticorruption port over the VM Service calls of SPEC-0012 section 7.
#[async_trait]
pub trait AccessibilityGateway: Send + Sync {
    /// `getVM().operatingSystem`.
    async fn operating_system(&self, id: &SessionId) -> Result<String, String>;
    /// `SemanticsBinding.instance.ensureSemantics()`; returns the handle's object id.
    async fn ensure_semantics(&self, id: &SessionId, isolate_id: &str) -> Result<String, String>;
    /// `invoke(handle, 'dispose')`.
    async fn dispose_semantics(&self, id: &SessionId, isolate_id: &str, handle: &str) -> Result<(), String>;
    /// `ext.flutter.debugDumpSemanticsTreeInTraversalOrder`, as text.
    async fn dump_semantics(&self, id: &SessionId, isolate_id: &str) -> Result<String, String>;
}

#[derive(Clone, Default)]
pub struct AccessibilityView {
    /// `false` for profile sessions: nothing is called (CA-10).
    pub debug: bool,
    pub connected: bool,
    pub semantics_enabled: bool,
    pub busy: bool,
    pub tree: Option<Arc<SemanticsTree>>,
    pub issues: Arc<Vec<A11yIssue>>,
    pub min_tap_target: f64,
    pub captured_at: Option<i64>,
    pub failure: Option<String>,
}

struct Entry {
    audit: AccessibilityAudit,
    main: IsolateRef,
    connected: bool,
    debug: bool,
    busy: bool,
    min_tap_target: Option<f64>,
    failure: Option<String>,
    // Shared with views so the UI copies a pointer per frame, not the tree.
    tree: Option<Arc<SemanticsTree>>,
    issues: Arc<Vec<A11yIssue>>,
}

// shortcut: state of ended sessions stays until exit (one tree each), as in the inspector.
pub struct AccessibilityService {
    gateway: Arc<dyn AccessibilityGateway>,
    clock: Arc<dyn Clock>,
    bus: EventBus,
    entries: Mutex<HashMap<SessionId, Entry>>,
}

impl AccessibilityService {
    pub fn new(gateway: Arc<dyn AccessibilityGateway>, clock: Arc<dyn Clock>, bus: EventBus) -> Arc<Self> {
        Arc::new(Self { gateway, clock, bus, entries: Mutex::default() })
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<SessionId, Entry>> {
        self.entries.lock().expect("accessibility state poisoned")
    }

    pub fn start(self: &Arc<Self>) -> JoinHandle<()> {
        let this = self.clone();
        let mut sub = self.bus.subscribe();
        tokio::spawn(async move {
            while let Some(ev) = sub.next().await {
                match as_event::<SessionEvent>(&ev) {
                    Some(SessionEvent::Connected { session_id, build_mode, main_isolate }) => {
                        this.lock().entry(session_id.clone()).or_insert_with(|| Entry {
                            audit: AccessibilityAudit::default(),
                            main: main_isolate.clone(),
                            connected: true,
                            debug: *build_mode == BuildMode::Debug,
                            busy: false,
                            min_tap_target: None,
                            failure: None,
                            tree: None,
                            issues: Arc::default(),
                        });
                    }
                    Some(SessionEvent::MainIsolateChanged { session_id, current, .. }) => {
                        if let Some(e) = this.lock().get_mut(session_id) {
                            e.main = current.clone();
                        }
                    }
                    Some(SessionEvent::BuildModeChanged { session_id, build_mode: BuildMode::Debug }) => {
                        if let Some(e) = this.lock().get_mut(session_id) {
                            e.debug = true;
                        }
                    }
                    Some(SessionEvent::Disconnected { session_id }) => {
                        if let Some(e) = this.lock().get_mut(session_id) {
                            e.connected = false;
                        }
                        this.release(session_id).await;
                    }
                    _ => {}
                }
            }
        })
    }

    /// Main isolate, only for a connected debug session (CA-10).
    fn target(&self, id: &SessionId) -> Option<String> {
        self.lock().get(id).filter(|e| e.debug && e.connected).map(|e| e.main.id.clone())
    }

    fn update(&self, id: &SessionId, f: impl FnOnce(&mut Entry)) {
        if let Some(e) = self.lock().get_mut(id) {
            f(e);
        }
    }

    pub fn view(&self, id: &SessionId) -> AccessibilityView {
        let entries = self.lock();
        let Some(e) = entries.get(id) else { return AccessibilityView::default() };
        AccessibilityView {
            debug: e.debug,
            connected: e.connected,
            semantics_enabled: e.audit.semantics_enabled(),
            busy: e.busy,
            tree: e.tree.clone(),
            issues: e.issues.clone(),
            min_tap_target: e.min_tap_target.unwrap_or(48.0),
            captured_at: e.audit.captured_at(),
            failure: e.failure.clone(),
        }
    }

    /// "Ligar e analisar": asks the framework for semantics, keeps the handle, then analyses (CA-07).
    pub async fn enable_and_analyze(&self, id: &SessionId) {
        let Some(isolate_id) = self.target(id) else { return };
        if self.view(id).semantics_enabled {
            return self.analyze(id).await;
        }
        self.update(id, |e| e.busy = true);
        match self.gateway.ensure_semantics(id, &isolate_id).await {
            Ok(handle) => {
                let event = self.lock().get_mut(id).map(|e| e.audit.enabled(id, handle));
                if let Some(event) = event {
                    self.bus.publish(event);
                }
                self.analyze(id).await;
            }
            Err(f) => self.update(id, |e| (e.busy, e.failure) = (false, Some(f))),
        }
    }

    /// Reads the tree and applies the rules.
    pub async fn analyze(&self, id: &SessionId) {
        let Some(isolate_id) = self.target(id) else { return };
        self.update(id, |e| e.busy = true);
        let known = self.lock().get(id).and_then(|e| e.min_tap_target);
        let min = match known {
            Some(m) => Ok(m),
            None => self.gateway.operating_system(id).await.map(|os| min_tap_target(&os)),
        };
        let dump = self.gateway.dump_semantics(id, &isolate_id).await;
        let now = self.clock.now_ms();
        let event = {
            let mut entries = self.lock();
            let Some(e) = entries.get_mut(id) else { return };
            e.busy = false;
            match min.and_then(|m| Ok((m, dump?))) {
                Ok((min, text)) => {
                    let event = e.audit.completed(id, parse_semantics_dump(&text), min, now);
                    e.min_tap_target = Some(min);
                    e.failure = None;
                    e.tree = e.audit.tree().cloned().map(Arc::new);
                    e.issues = Arc::new(e.audit.issues().to_vec());
                    Some(event)
                }
                Err(f) => {
                    e.failure = Some(f);
                    None
                }
            }
        };
        if let Some(event) = event {
            self.bus.publish(event);
        }
    }

    /// "Desligar semântica" or `SessionDisconnected`: disposes the handle once (CA-08).
    /// After a disconnect the call is best effort: the app usually ends with the connection.
    pub async fn release(&self, id: &SessionId) {
        let released = {
            let mut entries = self.lock();
            let Some(e) = entries.get_mut(id) else { return };
            e.audit.release(id).map(|(handle, event)| (handle, event, e.main.id.clone()))
        };
        let Some((handle, event, isolate_id)) = released else { return };
        let _ = self.gateway.dispose_semantics(id, &isolate_id, &handle).await; // an expired handle is fine
        self.bus.publish(event);
    }

    /// Releases every handle on exit.
    pub async fn stop(&self) {
        let ids: Vec<SessionId> = self.lock().keys().cloned().collect();
        for id in ids {
            self.release(&id).await;
        }
    }
}
