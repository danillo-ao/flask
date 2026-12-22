//! Casos de uso e portas do contexto Session.
use super::domain::{BuildMode, DebugSession, DebugSessionState, SessionEvent, SessionTarget, VmServiceUri};
use crate::contexts::bridge::public::BridgeEvent;
use crate::shared_kernel::{EventBus, IsolateRef, SessionId, as_event};
use async_trait::async_trait;
use serde_json::{Map, Value};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::broadcast;
use tokio::task::JoinHandle;

pub const MAX_RETAINED_DISCONNECTED: usize = 10;
const FLUTTER_VERSION_TIMEOUT: Duration = Duration::from_secs(5);

/// A VM Service RPC failed.
#[derive(Clone, Debug, PartialEq)]
pub enum VmCallError {
    /// The VM answered with an error response.
    Rpc { code: i64, message: String, details: Option<String> },
    /// The method is on the forbidden list (SPEC-0002 section 7); nothing was sent.
    Forbidden(String),
    /// The connection is gone.
    Closed,
}

impl std::fmt::Display for VmCallError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Rpc { code, message, .. } => write!(f, "VM error {code}: {message}"),
            Self::Forbidden(m) => write!(f, "método proibido: {m}"),
            Self::Closed => f.write_str("conexão encerrada"),
        }
    }
}

/// One event of a VM Service stream, as the VM sent it (the `Event` object).
#[derive(Clone, Debug)]
pub struct StreamEvent {
    pub stream: String,
    pub event: Value,
}

/// Raw access to the session's single VM Service connection, for tools that
/// need streams and calls beyond the session lifecycle. Payloads are the VM's
/// JSON, so no protocol type crosses the context boundary. Every outgoing
/// method goes through the forbidden-methods guard.
#[async_trait]
pub trait VmChannel: Send + Sync {
    /// `streamListen`; listening twice to the same stream is not an error.
    async fn listen_stream(&self, stream: &str) -> Result<(), VmCallError>;
    /// Every stream event of the connection; filter by [`StreamEvent::stream`].
    fn events(&self) -> broadcast::Receiver<StreamEvent>;
    async fn call(&self, method: &str, params: Map<String, Value>) -> Result<Value, VmCallError>;
}

/// Published by Session: the channel of a connected session.
pub trait VmChannels: Send + Sync {
    /// `None` unless the session is connected.
    fn channel_of(&self, id: &SessionId) -> Option<Arc<dyn VmChannel>>;
}

/// Isolate lifecycle as seen on the VM Service `Isolate` stream.
#[derive(Clone, Debug)]
pub enum VmIsolateEvent {
    Started(IsolateRef),
    Exited(String),
    /// Hot reload finished on the isolate.
    Reloaded(IsolateRef),
    /// `ServiceExtensionAdded`: the isolate registered `extension`.
    ExtensionAdded {
        isolate_id: String,
        extension: String,
    },
}

/// Result of handshake steps 1-4 (SPEC-0002 section 7).
pub struct VmHandshake {
    /// "major.minor" from getVersion.
    pub protocol_version: String,
    /// Non-system isolates from getVM, in start order.
    pub isolates: Vec<IsolateRef>,
    /// `getVM.operatingSystem` (SPEC-0026).
    pub operating_system: Option<String>,
    /// `getVM.version`, raw.
    pub dart_version: Option<String>,
}

/// Result of handshake steps 5-6 for the main isolate.
pub struct VmIsolateProbe {
    pub runnable: bool,
    /// `ext.flutter.debugPaint` registered on the isolate => debug build.
    pub debug_service_extensions: bool,
}

/// Failure to connect; the text is shown to the user.
#[derive(Debug)]
pub struct VmServiceConnectionError(pub String);

/// One live connection to a target app. Never exposes execution control.
#[async_trait]
pub trait VmServiceConnection: VmChannel {
    fn isolate_events(&self) -> broadcast::Receiver<VmIsolateEvent>;
    /// Completes when the socket closes, by the remote side or by `close`.
    async fn closed(&self);
    async fn probe_isolate(&self, isolate_id: &str) -> Result<VmIsolateProbe, VmServiceConnectionError>;
    async fn close(&self);
}

#[async_trait]
pub trait VmServiceGateway: Send + Sync {
    /// Opens the WebSocket on `uri` (already normalized `ws(s)://.../ws`) and
    /// runs getVersion, getVM and streamListen('Isolate'). The caller owns the
    /// timeout and drops the future on expiry, which must close the socket.
    async fn connect(&self, uri: &str)
    -> Result<(Arc<dyn VmServiceConnection>, VmHandshake), VmServiceConnectionError>;
}

/// `discovered` is shown as `connecting` by the UI.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionStatus {
    Connecting,
    Connected,
    Failed,
    Disconnected,
}

#[derive(Clone, Debug)]
pub struct SessionView {
    pub id: SessionId,
    pub name: String,
    pub workspace_folder: Option<String>,
    pub status: SessionStatus,
    pub build_mode: Option<BuildMode>,
    pub protocol_version: Option<String>,
    pub failure_reason: Option<String>,
    pub isolates: Vec<IsolateRef>,
    pub main_isolate: Option<IsolateRef>,
    pub target: SessionTarget,
}

#[derive(Clone, Debug, Default)]
pub struct SessionsSnapshot {
    /// Oldest first.
    pub sessions: Vec<SessionView>,
    pub active_id: Option<SessionId>,
}

struct Entry {
    session: DebugSession,
    connection: Option<Arc<dyn VmServiceConnection>>,
    tasks: Vec<JoinHandle<()>>,
}

#[derive(Default)]
struct State {
    entries: Vec<Entry>, // oldest first
    active: Option<SessionId>,
}

impl State {
    fn find(&self, id: &SessionId) -> Option<usize> {
        self.entries.iter().position(|e| &e.session.session_id == id)
    }
    fn latest_connected(&self) -> Option<SessionId> {
        self.entries
            .iter()
            .rev()
            .find(|e| e.session.state() == DebugSessionState::Connected)
            .map(|e| e.session.session_id.clone())
    }
}

/// Owns every [`DebugSession`]: reacts to the bridge events, runs the handshake
/// through [`VmServiceGateway`] and keeps the isolate list current.
pub struct SessionService {
    gateway: Arc<dyn VmServiceGateway>,
    bus: EventBus,
    handshake_timeout: Duration,
    state: Mutex<State>,
}

impl SessionService {
    pub fn new(gateway: Arc<dyn VmServiceGateway>, bus: EventBus, handshake_timeout: Duration) -> Arc<Self> {
        Arc::new(Self { gateway, bus, handshake_timeout, state: Mutex::default() })
    }

    /// Starts reacting to bridge events. Events are handled one at a time;
    /// the slow handshake runs in its own task.
    pub fn start(self: &Arc<Self>) -> JoinHandle<()> {
        let this = self.clone();
        let mut sub = self.bus.subscribe();
        tokio::spawn(async move {
            while let Some(ev) = sub.next().await {
                match as_event::<BridgeEvent>(&ev) {
                    Some(BridgeEvent::SessionStarted { session_id, name, workspace_folder, device_name }) => {
                        this.on_started(session_id, name, workspace_folder, device_name.as_deref());
                    }
                    Some(BridgeEvent::VmServiceUriReceived { session_id, uri }) => {
                        this.on_uri(session_id.clone(), uri);
                    }
                    Some(BridgeEvent::SessionEnded { session_id }) => this.disconnect(session_id),
                    _ => {}
                }
            }
        })
    }

    pub fn stop(&self) {
        let ids: Vec<_> = self.lock().entries.iter().map(|e| e.session.session_id.clone()).collect();
        for id in ids {
            self.disconnect(&id);
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().expect("session state poisoned")
    }

    fn publish(&self, events: Vec<SessionEvent>) {
        for e in events {
            self.bus.publish(e);
        }
    }

    pub fn current(&self) -> SessionsSnapshot {
        let s = self.lock();
        SessionsSnapshot { sessions: s.entries.iter().map(|e| view(&e.session)).collect(), active_id: s.active.clone() }
    }

    pub fn select(&self, id: &SessionId) {
        let mut s = self.lock();
        if s.find(id).is_some() {
            s.active = Some(id.clone());
        }
    }

    /// Only for `disconnected` sessions; no-op otherwise.
    pub fn remove(&self, id: &SessionId) {
        let mut s = self.lock();
        let Some(i) = s.find(id) else { return };
        if s.entries[i].session.state() != DebugSessionState::Disconnected {
            return;
        }
        s.entries.remove(i);
        if s.active.as_ref() == Some(id) {
            s.active = s.latest_connected();
        }
    }

    fn on_started(&self, id: &SessionId, name: &str, folder: &Option<String>, device: Option<&str>) {
        let mut s = self.lock();
        if let Some(i) = s.find(id) {
            // A new IDE session never revives a disconnected one: replace it.
            if s.entries[i].session.state() != DebugSessionState::Disconnected {
                return;
            }
            s.entries.remove(i);
        }
        let mut session = DebugSession::new(id.clone(), name.to_string(), folder.clone());
        session.set_device_name(device);
        let event = session.discovered();
        s.entries.push(Entry { session, connection: None, tasks: vec![] });
        self.publish(vec![event]);
    }

    fn on_uri(self: &Arc<Self>, id: SessionId, raw: &str) {
        let parsed = VmServiceUri::parse(raw);
        let uri = {
            let mut s = self.lock();
            let Some(i) = s.find(&id) else { return };
            let session = &mut s.entries[i].session;
            if session.state() != DebugSessionState::Discovered {
                return;
            }
            match parsed {
                Err(reason) => {
                    let events = session.fail(reason);
                    self.publish(events);
                    return;
                }
                Ok(uri) => {
                    session.start_connecting(uri.clone());
                    uri
                }
            }
        };
        let this = self.clone();
        tokio::spawn(async move { this.handshake(id, uri).await });
    }

    fn fail(&self, id: &SessionId, reason: String) {
        let mut s = self.lock();
        if let Some(i) = s.find(id) {
            let events = s.entries[i].session.fail(reason);
            self.publish(events);
        }
    }

    async fn handshake(self: Arc<Self>, id: SessionId, uri: VmServiceUri) {
        let attempt = tokio::time::timeout(self.handshake_timeout, self.connect(uri.as_str())).await;
        let (connection, hs, probe) = match attempt {
            Err(_) => {
                let secs = self.handshake_timeout.as_secs();
                return self.fail(&id, format!("tempo esgotado ({secs} s)"));
            }
            Ok(Err(e)) => return self.fail(&id, e.0),
            Ok(Ok(ready)) => ready,
        };
        if let Some(rejected) = self.finish_connect(&id, connection, hs, &probe) {
            rejected.close().await; // removed or ended while handshaking
        }
    }

    /// Applies a finished handshake; hands the connection back when it is no longer wanted.
    fn finish_connect(
        self: &Arc<Self>,
        id: &SessionId,
        connection: Arc<dyn VmServiceConnection>,
        hs: VmHandshake,
        probe: &VmIsolateProbe,
    ) -> Option<Arc<dyn VmServiceConnection>> {
        let mut s = self.lock();
        let i = s.find(id)?;
        if s.entries[i].session.state() != DebugSessionState::Connecting {
            return Some(connection);
        }
        let mode = if probe.debug_service_extensions { BuildMode::Debug } else { BuildMode::Profile };
        let session = &mut s.entries[i].session;
        let mut events = session.connect(hs.protocol_version, hs.isolates, mode);
        events.extend(session.resolve_vm(hs.operating_system.as_deref(), hs.dart_version.as_deref()));
        self.publish(events);
        // Only after `Connected` is out: the Flutter version never delays it (SPEC-0026 CA-06).
        let (this, sid, conn) = (self.clone(), id.clone(), connection.clone());
        let flutter_task = tokio::spawn(async move { this.watch_flutter_version(&sid, conn.as_ref()).await });
        let (this, sid) = (self.clone(), id.clone());
        let mut rx = connection.isolate_events();
        let isolate_task = tokio::spawn(async move {
            loop {
                match rx.recv().await {
                    Ok(ev) => this.on_isolate_event(&sid, ev),
                    Err(broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(broadcast::error::RecvError::Closed) => break,
                }
            }
        });
        let (this, sid, conn) = (self.clone(), id.clone(), connection.clone());
        let closed_task = tokio::spawn(async move {
            conn.closed().await;
            this.disconnect(&sid);
        });
        let entry = &mut s.entries[i];
        entry.connection = Some(connection);
        entry.tasks = vec![isolate_task, closed_task, flutter_task];
        if s.active.is_none() {
            s.active = Some(id.clone());
        }
        None
    }

    async fn connect(
        &self,
        uri: &str,
    ) -> Result<(Arc<dyn VmServiceConnection>, VmHandshake, VmIsolateProbe), VmServiceConnectionError> {
        let (connection, hs) = self.gateway.connect(uri).await?;
        let Some(main) = DebugSession::pick_main(&hs.isolates) else {
            connection.close().await;
            return Err(VmServiceConnectionError("nenhum isolate encontrado".into()));
        };
        match connection.probe_isolate(&main.id).await {
            Ok(p) if p.runnable => Ok((connection, hs, p)),
            Ok(_) => {
                connection.close().await;
                Err(VmServiceConnectionError("isolate principal não está executável".into()))
            }
            Err(e) => {
                connection.close().await;
                Err(e)
            }
        }
    }

    /// Calls the method the `flutterVersion` service registered (now or later) once.
    /// Without the service, or on failure, the version stays absent, silently.
    async fn watch_flutter_version(&self, id: &SessionId, conn: &dyn VmServiceConnection) {
        let mut rx = conn.events(); // before listening: the VM replays existing registrations
        if conn.listen_stream("Service").await.is_err() {
            return;
        }
        let method = loop {
            match rx.recv().await {
                Ok(StreamEvent { stream, event })
                    if stream == "Service"
                        && event["kind"] == "ServiceRegistered"
                        && event["service"] == "flutterVersion" =>
                {
                    let Some(m) = event["method"].as_str() else { return };
                    break m.to_string();
                }
                Ok(_) | Err(broadcast::error::RecvError::Lagged(_)) => {}
                Err(broadcast::error::RecvError::Closed) => return,
            }
        };
        let Ok(Ok(result)) = tokio::time::timeout(FLUTTER_VERSION_TIMEOUT, conn.call(&method, Map::new())).await else {
            return;
        };
        let Some(version) = result["frameworkVersion"].as_str() else { return };
        let mut s = self.lock();
        if let Some(i) = s.find(id) {
            let events = s.entries[i].session.resolve_flutter_version(version);
            self.publish(events);
        }
    }

    fn on_isolate_event(&self, id: &SessionId, ev: VmIsolateEvent) {
        let mut s = self.lock();
        let Some(i) = s.find(id) else { return };
        let session = &mut s.entries[i].session;
        let events = match ev {
            VmIsolateEvent::Started(iso) => session.isolate_started(iso),
            VmIsolateEvent::Exited(iso_id) => session.isolate_exited(&iso_id),
            VmIsolateEvent::Reloaded(iso) => session.isolate_reloaded(&iso.id),
            VmIsolateEvent::ExtensionAdded { isolate_id, extension } => {
                session.service_extension_added(&isolate_id, &extension)
            }
        };
        self.publish(events);
    }

    fn disconnect(&self, id: &SessionId) {
        let (connection, tasks) = {
            let mut s = self.lock();
            let Some(i) = s.find(id) else { return };
            let events = s.entries[i].session.disconnect();
            if events.is_empty() {
                return;
            }
            let entry = &mut s.entries[i];
            let connection = entry.connection.take();
            let tasks = std::mem::take(&mut entry.tasks);
            self.publish(events);
            if s.active.as_ref() == Some(id) {
                s.active = s.latest_connected();
            }
            evict_old_disconnected(&mut s);
            (connection, tasks)
        };
        // The closing task may be the caller: abort the others, close in the background.
        for t in tasks {
            t.abort();
        }
        if let Some(c) = connection {
            tokio::spawn(async move { c.close().await });
        }
    }
}

fn evict_old_disconnected(s: &mut State) {
    let gone: Vec<SessionId> = s
        .entries
        .iter()
        .filter(|e| e.session.state() == DebugSessionState::Disconnected)
        .map(|e| e.session.session_id.clone())
        .collect();
    let excess = gone.len().saturating_sub(MAX_RETAINED_DISCONNECTED);
    for id in gone.into_iter().take(excess) {
        s.entries.retain(|e| e.session.session_id != id);
    }
}

fn view(s: &DebugSession) -> SessionView {
    SessionView {
        id: s.session_id.clone(),
        name: s.name.clone(),
        workspace_folder: s.workspace_folder.clone(),
        status: match s.state() {
            DebugSessionState::Discovered | DebugSessionState::Connecting => SessionStatus::Connecting,
            DebugSessionState::Connected => SessionStatus::Connected,
            DebugSessionState::Failed => SessionStatus::Failed,
            DebugSessionState::Disconnected => SessionStatus::Disconnected,
        },
        build_mode: s.build_mode(),
        protocol_version: s.protocol_version().map(str::to_string),
        failure_reason: s.failure_reason().map(str::to_string),
        isolates: s.isolates(),
        main_isolate: s.main_isolate().cloned(),
        target: s.target().clone(),
    }
}

impl VmChannels for SessionService {
    fn channel_of(&self, id: &SessionId) -> Option<Arc<dyn VmChannel>> {
        let s = self.lock();
        let i = s.find(id)?;
        let c: Arc<dyn VmChannel> = s.entries[i].connection.clone()?;
        Some(c)
    }
}
