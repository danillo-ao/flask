//! Casos de uso do debug console (SPEC-0003, SPEC-0011).
use super::domain::{
    ConsoleLog, Evaluation, EvaluationState, LogEntry, LogLevel, LogRecord, LogSource, StackFrame, StructuredValue,
};
use crate::contexts::bridge::public::BridgeEvent;
use crate::contexts::session::public::SessionEvent;
use crate::shared_kernel::{EventBus, IsolateRef, SessionId, as_event};
use async_trait::async_trait;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::{Arc, Mutex};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

pub const MAX_EVALUATION_HISTORY: usize = 100;

pub enum EvaluationOutcome {
    Succeeded(String),
    Failed(String),
}

/// The session's current main isolate, read when an event names no isolate.
pub type MainIsolate = Arc<dyn Fn() -> IsolateRef + Send + Sync>;

/// Anticorruption port over the VM Service (SPEC-0003 and SPEC-0011 section 7).
#[async_trait]
pub trait ConsoleGateway: Send + Sync {
    /// Starts collecting the app output of every isolate of `id`; one record
    /// per entry. Ends when the session's connection ends.
    fn collect(&self, id: &SessionId, main_isolate: MainIsolate) -> mpsc::UnboundedReceiver<LogRecord>;

    /// Fields of a Dart object; `None` when it is no longer available
    /// (collected, expired, RPC error or timeout).
    async fn expand_object(
        &self,
        id: &SessionId,
        isolate_id: &str,
        object_id: &str,
    ) -> Option<Vec<(String, StructuredValue)>>;

    /// Evaluates `expression` in the root library of `isolate_id`.
    /// Never fails: every failure is an `EvaluationOutcome::Failed`.
    async fn evaluate(&self, id: &SessionId, isolate_id: &str, expression: &str) -> EvaluationOutcome;
}

/// Console filters; the buffer is never touched by them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConsoleFilter {
    pub min_level: LogLevel,
    pub sources: HashSet<LogSource>,
    /// Case-insensitive substring of message, error or logger name.
    pub text: String,
    /// Isolate ids; empty = all.
    pub isolates: HashSet<String>,
    /// Logger names; empty = all. When set, only `logging` entries can match.
    pub loggers: HashSet<String>,
}

impl Default for ConsoleFilter {
    fn default() -> Self {
        Self {
            min_level: LogLevel::Finest,
            sources: LogSource::ALL.into_iter().filter(|s| s.shown_by_default()).collect(),
            text: String::new(),
            isolates: HashSet::new(),
            loggers: HashSet::new(),
        }
    }
}

impl ConsoleFilter {
    pub fn matches(&self, e: &LogEntry) -> bool {
        if e.level.value() < self.min_level.value() || !self.sources.contains(&e.source) {
            return false;
        }
        if !self.isolates.is_empty() && !self.isolates.contains(&e.isolate_id) {
            return false;
        }
        if !self.loggers.is_empty() && !e.logger_name.as_ref().is_some_and(|n| self.loggers.contains(n)) {
            return false;
        }
        if self.text.is_empty() {
            return true;
        }
        let needle = self.text.to_lowercase();
        let has = |s: &str| s.to_lowercase().contains(&needle);
        has(&e.message) || e.error.as_deref().is_some_and(has) || e.logger_name.as_deref().is_some_and(has)
    }
}

#[derive(Clone, Default)]
pub struct ConsoleView {
    /// Entries that pass the filter, oldest first.
    pub entries: Vec<Arc<LogEntry>>,
    /// Entries in the buffer before filtering.
    pub total_count: usize,
    pub dropped_count: usize,
    pub filter: ConsoleFilter,
    /// Isolates seen in the session, in order of their first entry.
    pub isolates: Vec<IsolateRef>,
    /// Ids of isolates that exited; their entries stay in the buffer.
    pub exited_isolates: HashSet<String>,
    /// Logger names seen in the session.
    pub loggers: Vec<String>,
}

/// State of an on-demand object expansion (SPEC-0011 section 6).
#[derive(Clone, Debug, PartialEq)]
pub enum Expansion {
    Loading,
    Loaded(Vec<(String, StructuredValue)>),
    Unavailable,
}

#[derive(Clone, Debug)]
pub struct EvaluationView {
    pub expression: String,
    pub state: EvaluationState,
    pub result_text: Option<String>,
    pub error_text: Option<String>,
}

struct Console {
    log: ConsoleLog,
    main: Arc<Mutex<IsolateRef>>,
    filter: ConsoleFilter,
    evaluations: Vec<(u64, Evaluation)>,
    collecting: Option<JoinHandle<()>>,
    isolates: Vec<IsolateRef>,
    exited: HashSet<String>,
    loggers: BTreeSet<String>,
    /// Keyed by (isolate id, object id).
    expansions: HashMap<(String, String), Expansion>,
}

impl Console {
    fn append(&mut self, record: LogRecord) -> super::domain::ConsoleEvent {
        if !self.isolates.iter().any(|i| i.id == record.isolate_id) {
            self.isolates.push(IsolateRef { id: record.isolate_id.clone(), name: record.isolate.clone() });
        }
        if let Some(n) = &record.logger_name {
            self.loggers.insert(n.clone());
        }
        self.log.append(record)
    }
}

#[derive(Default)]
struct State {
    consoles: HashMap<SessionId, Console>,
    next_evaluation: u64,
}

/// Collects the app output of each connected session and evaluates expressions.
// shortcut: consoles of ended sessions stay until exit (max 20 000 entries
// each); drop them when Session publishes an eviction event.
pub struct ConsoleService {
    gateway: Arc<dyn ConsoleGateway>,
    bus: EventBus,
    state: Mutex<State>,
}

impl ConsoleService {
    pub fn new(gateway: Arc<dyn ConsoleGateway>, bus: EventBus) -> Arc<Self> {
        Arc::new(Self { gateway, bus, state: Mutex::default() })
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().expect("console state poisoned")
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
                        if let Some(c) = this.lock().consoles.get(session_id) {
                            *c.main.lock().expect("main poisoned") = current.clone();
                        }
                    }
                    Some(SessionEvent::IsolateExited { session_id, isolate }) => {
                        if let Some(c) = this.lock().consoles.get_mut(session_id) {
                            c.exited.insert(isolate.id.clone());
                        }
                    }
                    Some(SessionEvent::Disconnected { session_id }) => {
                        if let Some(t) = this.lock().consoles.get_mut(session_id).and_then(|c| c.collecting.take()) {
                            t.abort();
                        }
                    }
                    _ => {}
                }
            }
        })
    }

    pub fn stop(&self) {
        for c in self.lock().consoles.values_mut() {
            if let Some(t) = c.collecting.take() {
                t.abort();
            }
        }
    }

    fn on_connected(self: &Arc<Self>, id: &SessionId, main: &IsolateRef) {
        let mut s = self.lock();
        if s.consoles.contains_key(id) {
            return;
        }
        let main = Arc::new(Mutex::new(main.clone()));
        let name_of = main.clone();
        let mut records = self.gateway.collect(id, Arc::new(move || name_of.lock().expect("main poisoned").clone()));
        let (this, sid) = (self.clone(), id.clone());
        let task = tokio::spawn(async move {
            while let Some(record) = records.recv().await {
                let event = this.lock().consoles.get_mut(&sid).map(|c| c.append(record));
                if let Some(e) = event {
                    this.bus.publish(e);
                }
            }
        });
        s.consoles.insert(
            id.clone(),
            Console {
                log: ConsoleLog::new(id.clone()),
                main,
                filter: ConsoleFilter::default(),
                evaluations: vec![],
                collecting: Some(task),
                isolates: vec![],
                exited: HashSet::new(),
                loggers: BTreeSet::new(),
                expansions: HashMap::new(),
            },
        );
    }

    pub fn view(&self, id: &SessionId) -> ConsoleView {
        let s = self.lock();
        let Some(c) = s.consoles.get(id) else { return ConsoleView::default() };
        ConsoleView {
            entries: c.log.entries().filter(|e| c.filter.matches(e)).cloned().collect(),
            total_count: c.log.len(),
            dropped_count: c.log.dropped_count(),
            filter: c.filter.clone(),
            isolates: c.isolates.clone(),
            exited_isolates: c.exited.clone(),
            loggers: c.loggers.iter().cloned().collect(),
        }
    }

    pub fn expansion(&self, id: &SessionId, isolate_id: &str, object_id: &str) -> Option<Expansion> {
        let s = self.lock();
        s.consoles.get(id)?.expansions.get(&(isolate_id.to_string(), object_id.to_string())).cloned()
    }

    /// `getObject` in the entry's isolate; a second request while one is
    /// loaded or loading does nothing.
    pub async fn expand_object(&self, id: &SessionId, isolate_id: &str, object_id: &str) {
        let key = (isolate_id.to_string(), object_id.to_string());
        {
            let mut s = self.lock();
            let Some(c) = s.consoles.get_mut(id) else { return };
            if matches!(c.expansions.get(&key), Some(Expansion::Loading | Expansion::Loaded(_))) {
                return;
            }
            c.expansions.insert(key.clone(), Expansion::Loading);
        }
        let result = match self.gateway.expand_object(id, isolate_id, object_id).await {
            Some(fields) => Expansion::Loaded(fields),
            None => Expansion::Unavailable,
        };
        if let Some(c) = self.lock().consoles.get_mut(id) {
            c.expansions.insert(key, result);
        }
    }

    /// Evaluations of the session, oldest first (at most 100).
    pub fn evaluations(&self, id: &SessionId) -> Vec<EvaluationView> {
        let s = self.lock();
        s.consoles.get(id).map_or_else(Vec::new, |c| {
            c.evaluations
                .iter()
                .map(|(_, e)| EvaluationView {
                    expression: e.expression.clone(),
                    state: e.state(),
                    result_text: e.result_text().map(str::to_string),
                    error_text: e.error_text().map(str::to_string),
                })
                .collect()
        })
    }

    pub fn set_filter(&self, id: &SessionId, filter: ConsoleFilter) {
        if let Some(c) = self.lock().consoles.get_mut(id) {
            c.filter = filter;
        }
    }

    pub fn clear(&self, id: &SessionId) {
        let event = self.lock().consoles.get_mut(id).map(|c| {
            c.expansions.clear();
            c.log.clear()
        });
        if let Some(e) = event {
            self.bus.publish(e);
        }
    }

    /// Rejects blank expressions without calling the VM.
    pub async fn evaluate(&self, id: &SessionId, expression: &str) {
        let Ok(evaluation) = Evaluation::start(expression) else { return };
        let (key, isolate_id, expr) = {
            let mut s = self.lock();
            s.next_evaluation += 1;
            let key = s.next_evaluation;
            let Some(c) = s.consoles.get_mut(id) else { return };
            let expr = evaluation.expression.clone();
            c.evaluations.push((key, evaluation));
            if c.evaluations.len() > MAX_EVALUATION_HISTORY {
                c.evaluations.remove(0);
            }
            (key, c.main.lock().expect("main poisoned").id.clone(), expr)
        };
        let outcome = self.gateway.evaluate(id, &isolate_id, &expr).await;
        let mut s = self.lock();
        let slot = s.consoles.get_mut(id).and_then(|c| c.evaluations.iter_mut().find(|(k, _)| *k == key));
        if let Some((_, e)) = slot {
            match outcome {
                EvaluationOutcome::Succeeded(t) => e.succeed(t),
                EvaluationOutcome::Failed(t) => e.fail(t),
            }
        }
    }

    /// Publishes `SourceLocationRequested` when `frame` has a location.
    pub fn open_frame(&self, id: &SessionId, frame: &StackFrame) {
        if let Some(location) = &frame.location {
            self.bus
                .publish(BridgeEvent::SourceLocationRequested { session_id: id.clone(), location: location.clone() });
        }
    }
}
