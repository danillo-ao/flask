//! Casos de uso e portas da Bridge (SPEC-0001, SPEC-0023).
use super::domain::{
    BridgeEvent, Hello, HelloOutcome, IdeDebugSession, IdeLink, IdeLinkState, RecentIdeSession, RecentIdeSessions,
    WorkspaceProject, classify_pubspec,
};
use crate::shared_kernel::{EventBus, SessionId, as_event, now_ms};
use async_trait::async_trait;
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, oneshot};

pub const BRIDGE_PROTOCOL_VERSION: i64 = 1;
const HELLO_TIMEOUT: Duration = Duration::from_secs(5);
const START_DEBUGGING_TIMEOUT: Duration = Duration::from_secs(10);

/// Heartbeat timers of SPEC-0023; tests inject short ones.
#[derive(Clone, Copy, Debug)]
pub struct BridgeTiming {
    /// `bridge.ping` per live link.
    pub heartbeat_every: Duration,
    /// Without a pong for longer than this, a link is unresponsive.
    pub silence_limit: Duration,
    /// A ping not answered within this is lost.
    pub ping_timeout: Duration,
}

impl Default for BridgeTiming {
    fn default() -> Self {
        Self {
            heartbeat_every: Duration::from_secs(5),
            silence_limit: Duration::from_secs(15),
            ping_timeout: Duration::from_secs(5),
        }
    }
}

fn micros(d: Duration) -> i64 {
    i64::try_from(d.as_micros()).unwrap_or(i64::MAX)
}

/// Server side of the bridge. Owns transport rules: 127.0.0.1 only, HTTP 403
/// on `Origin`, 1 MiB frame limit, JSON parsing. Malformed JSON, arrays
/// (batches) and oversized frames close the channel; they never reach
/// [`IncomingChannel::messages`].
#[async_trait]
pub trait BridgeTransport: Send + Sync {
    /// Binds 127.0.0.1:0; returns the bound port and one item per accepted upgrade.
    async fn start(&self) -> Result<(u16, mpsc::UnboundedReceiver<IncomingChannel>), String>;
    async fn stop(&self);
}

pub struct IncomingChannel {
    pub channel: Arc<dyn BridgeChannel>,
    /// Decoded JSON-RPC objects. Ends when the connection closes.
    pub messages: mpsc::UnboundedReceiver<Value>,
}

#[async_trait]
pub trait BridgeChannel: Send + Sync {
    fn send(&self, message: Value);
    /// Closes the connection. Idempotent.
    async fn close(&self);
    /// Closes with code 4000: the extension must not reconnect by backoff (SPEC-0023).
    async fn close_by_user(&self);
}

/// Writes/removes `~/Library/Application Support/Flask/bridge.json`.
#[async_trait]
pub trait DiscoveryFileStore: Send + Sync {
    /// Creates the directory (0700) if needed and writes the file (0600) with
    /// `{protocolVersion, port, token, pid}` (pid = this process).
    async fn publish(&self, protocol_version: i64, port: u16, token: &str) -> Result<(), String>;
    /// Deletes the file only if its `pid` is this process's.
    async fn retire(&self);
}

/// Read-only access to the projects on this machine (SPEC-0024).
pub trait ProjectFiles: Send + Sync {
    /// The `pubspec.yaml` of a `file:` workspace folder; None when missing or not local. Blocking.
    fn read_pubspec(&self, folder_uri: &str) -> Option<String>;
}

pub trait TokenGenerator: Send + Sync {
    /// 32 cryptographically random bytes, base64url.
    fn generate(&self) -> String;
}

/// Which side must be updated after a `protocolVersion` mismatch.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum BridgeVersionIssue {
    #[default]
    None,
    ExtensionOutdated,
    FlaskOutdated,
}

#[derive(Clone, Debug, Default)]
pub struct IdeLinkInfo {
    pub link_id: String,
    pub ide_name: String,
    pub ide_version: String,
    pub workspace_folders: Vec<String>,
    /// None for extensions that predate SPEC-0023.
    pub extension_version: Option<String>,
    /// False while unresponsive.
    pub responsive: bool,
    /// Since the last sign of life (pong or hello).
    pub silent_for: Duration,
    /// Since the last pong; None before the first one.
    pub last_heartbeat_age: Option<Duration>,
    pub latency_ms: Option<i64>,
    pub session_ids: Vec<SessionId>,
    /// Workspace folders of this link's sessions.
    pub session_folders: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct BridgeStatus {
    /// Live links (connected or unresponsive).
    pub links: Vec<IdeLinkInfo>,
    /// Latest mismatch seen.
    pub version_issue: BridgeVersionIssue,
    /// Most recent first.
    pub recent_sessions: Vec<RecentIdeSession>,
}

impl BridgeStatus {
    pub fn connected(&self) -> bool {
        !self.links.is_empty()
    }

    /// The link that owns `session`.
    pub fn link_of(&self, session: &SessionId) -> Option<&IdeLinkInfo> {
        self.links.iter().find(|l| l.session_ids.contains(session))
    }
}

/// Outgoing request correlation by id over a [`BridgeChannel`].
pub struct JsonRpcPeer {
    channel: Arc<dyn BridgeChannel>,
    next_id: AtomicI64,
    pending: Mutex<HashMap<i64, oneshot::Sender<Result<Value, String>>>>,
}

impl JsonRpcPeer {
    pub fn new(channel: Arc<dyn BridgeChannel>) -> Self {
        Self { channel, next_id: AtomicI64::new(1), pending: Mutex::default() }
    }

    pub async fn request(&self, method: &str, params: Option<Value>) -> Result<Value, String> {
        self.request_within(method, params, None).await
    }

    /// As [`Self::request`]; past `timeout` the request is forgotten and fails.
    pub async fn request_within(
        &self,
        method: &str,
        params: Option<Value>,
        timeout: Option<Duration>,
    ) -> Result<Value, String> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        self.pending.lock().expect("peer poisoned").insert(id, tx);
        let mut msg = json!({"jsonrpc": "2.0", "id": id, "method": method});
        if let Some(p) = params {
            msg["params"] = p;
        }
        self.channel.send(msg);
        let Some(limit) = timeout else { return rx.await.unwrap_or_else(|_| Err("channel closed".into())) };
        match tokio::time::timeout(limit, rx).await {
            Ok(r) => r.unwrap_or_else(|_| Err("channel closed".into())),
            Err(_) => {
                self.pending.lock().expect("peer poisoned").remove(&id);
                Err("timeout".into())
            }
        }
    }

    /// Consumes `message` if it is a response to one of our requests.
    /// Errors resolve the request with an error.
    pub fn handle_response(&self, message: &Map<String, Value>) -> bool {
        if message.contains_key("method") {
            return false;
        }
        let tx = message
            .get("id")
            .and_then(Value::as_i64)
            .and_then(|id| self.pending.lock().expect("peer poisoned").remove(&id));
        let Some(tx) = tx else { return true };
        let _ = tx.send(match message.get("error") {
            Some(e) => Err(format!("JSON-RPC error: {e}")),
            None => Ok(message.get("result").filter(|r| r.is_object()).cloned().unwrap_or_else(|| json!({}))),
        });
        true
    }

    pub fn fail_all(&self) {
        self.pending.lock().expect("peer poisoned").clear(); // dropping the senders fails the waiters
    }
}

struct LinkEntry {
    link: IdeLink,
    peer: Arc<JsonRpcPeer>,
    channel: Arc<dyn BridgeChannel>,
    /// Micros of the last `bridge.ping` sent; None before the first.
    last_ping: Option<i64>,
}

#[derive(Default)]
struct State {
    token: String,
    next_link_id: u32,
    links: Vec<LinkEntry>,
    owners: HashMap<SessionId, String>, // session -> link id
    version_issue: BridgeVersionIssue,
    recent: RecentIdeSessions,
}

impl State {
    fn entry(&mut self, link_id: &str) -> Option<&mut LinkEntry> {
        self.links.iter_mut().find(|l| l.link.link_id == link_id)
    }

    /// Bookkeeping for a session that ended: owner map, recent list, event.
    fn end_session(&mut self, session: IdeDebugSession, bus: &EventBus) {
        self.owners.remove(&session.session_id);
        self.recent.add(RecentIdeSession {
            name: session.name,
            workspace_folder: session.workspace_folder,
            started_at: session.started_at,
            ended_at: now_ms(),
        });
        bus.publish(BridgeEvent::SessionEnded { session_id: session.session_id });
    }
}

type Obj = Map<String, Value>;

pub struct BridgeService {
    transport: Arc<dyn BridgeTransport>,
    discovery: Arc<dyn DiscoveryFileStore>,
    tokens: Arc<dyn TokenGenerator>,
    bus: EventBus,
    flask_version: String,
    timing: BridgeTiming,
    /// Origin of Flask's micros clock (`bridge.ping` `sentAt`).
    epoch: Instant,
    state: Mutex<State>,
    tasks: Mutex<Vec<tokio::task::JoinHandle<()>>>,
    /// Accept loop of the current listener; replaced on restart.
    accept: Mutex<Option<tokio::task::JoinHandle<()>>>,
}

fn error_response(id: &Value, code: i64, message: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
}

impl BridgeService {
    pub fn new(
        transport: Arc<dyn BridgeTransport>,
        discovery: Arc<dyn DiscoveryFileStore>,
        tokens: Arc<dyn TokenGenerator>,
        bus: EventBus,
        flask_version: &str,
        timing: BridgeTiming,
    ) -> Arc<Self> {
        Arc::new(Self {
            transport,
            discovery,
            tokens,
            bus,
            flask_version: flask_version.to_string(),
            timing,
            epoch: Instant::now(),
            state: Mutex::default(),
            tasks: Mutex::default(),
            accept: Mutex::default(),
        })
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().expect("bridge state poisoned")
    }

    fn now_micros(&self) -> i64 {
        micros(self.epoch.elapsed())
    }

    /// Starts the transport, publishes the discovery file, begins accepting links.
    pub async fn start(self: &Arc<Self>) -> Result<(), String> {
        self.listen().await?;
        let this = self.clone();
        let tick = (self.timing.silence_limit / 15).min(self.timing.heartbeat_every).max(Duration::from_millis(5));
        let heartbeat = tokio::spawn(async move {
            loop {
                tokio::time::sleep(tick).await;
                this.heartbeat_tick();
            }
        });
        let this = self.clone();
        let mut sub = self.bus.subscribe();
        let locations = tokio::spawn(async move {
            while let Some(ev) = sub.next().await {
                if let Some(BridgeEvent::SourceLocationRequested { session_id, location }) =
                    as_event::<BridgeEvent>(&ev)
                {
                    this.open_location(session_id, location);
                }
            }
        });
        self.tasks.lock().expect("tasks poisoned").extend([heartbeat, locations]);
        Ok(())
    }

    /// Binds a listener on a fresh port, with a fresh token, and publishes both.
    async fn listen(self: &Arc<Self>) -> Result<(), String> {
        let (port, mut incoming) = self.transport.start().await?;
        let token = self.tokens.generate();
        self.lock().token.clone_from(&token);
        self.discovery.publish(BRIDGE_PROTOCOL_VERSION, port, &token).await?;
        let this = self.clone();
        let accept = tokio::spawn(async move {
            while let Some(inc) = incoming.recv().await {
                let this = this.clone();
                tokio::spawn(async move { this.run_link(inc).await });
            }
        });
        if let Some(old) = self.accept.lock().expect("accept poisoned").replace(accept) {
            old.abort();
        }
        Ok(())
    }

    /// Retires the discovery file, closes links (emitting `LinkLost`/`SessionEnded`), stops the transport.
    pub async fn stop(&self) {
        self.discovery.retire().await;
        for t in self.tasks.lock().expect("tasks poisoned").drain(..) {
            t.abort();
        }
        if let Some(a) = self.accept.lock().expect("accept poisoned").take() {
            a.abort();
        }
        self.close_all_links().await;
        self.transport.stop().await;
    }

    async fn close_all_links(&self) {
        let ids: Vec<String> = self.lock().links.iter().map(|l| l.link.link_id.clone()).collect();
        for id in ids {
            let channel = self.lock().entry(&id).map(|l| l.channel.clone());
            self.drop_link(&id, false);
            if let Some(c) = channel {
                c.close().await;
            }
        }
    }

    /// "Reiniciar bridge": closes every link, then listens on a new port with a
    /// new token and rewrites `bridge.json`. Extensions reconnect by watching the file.
    pub async fn restart(self: &Arc<Self>) -> Result<(), String> {
        self.transport.stop().await;
        if let Some(a) = self.accept.lock().expect("accept poisoned").take() {
            a.abort();
        }
        self.close_all_links().await;
        self.listen().await?;
        self.bus.publish(BridgeEvent::BridgeRestarted);
        Ok(())
    }

    /// "Desconectar": closes one link with code 4000.
    pub async fn disconnect(&self, link_id: &str) {
        let Some(channel) = self.lock().entry(link_id).map(|l| l.channel.clone()) else { return };
        self.drop_link(link_id, true);
        channel.close_by_user().await;
    }

    /// "Testar conexão": pings every live link now.
    pub fn test_connection(self: &Arc<Self>) {
        let now = self.now_micros();
        let due: Vec<_> = {
            let mut s = self.lock();
            s.links
                .iter_mut()
                .filter(|l| l.link.is_live())
                .map(|l| {
                    l.last_ping = Some(now);
                    (l.link.link_id.clone(), l.peer.clone())
                })
                .collect()
        };
        for (id, peer) in due {
            tokio::spawn(self.clone().ping(id, peer));
        }
    }

    /// Marks silent links unresponsive and pings the links whose timer elapsed.
    fn heartbeat_tick(self: &Arc<Self>) {
        let now = self.now_micros();
        let (every, limit) = (micros(self.timing.heartbeat_every), micros(self.timing.silence_limit));
        let mut due = vec![];
        {
            let mut s = self.lock();
            for l in s.links.iter_mut() {
                if l.link.check_silence(now, limit) {
                    self.bus.publish(BridgeEvent::LinkUnresponsive { link_id: l.link.link_id.clone() });
                }
                if l.link.is_live() && now - l.last_ping.unwrap_or_else(|| l.link.last_contact()) >= every {
                    l.last_ping = Some(now);
                    due.push((l.link.link_id.clone(), l.peer.clone()));
                }
            }
        }
        for (id, peer) in due {
            tokio::spawn(self.clone().ping(id, peer));
        }
    }

    /// One `bridge.ping`; a lost ping changes nothing (silence does the rest).
    async fn ping(self: Arc<Self>, link_id: String, peer: Arc<JsonRpcPeer>) {
        let sent_at = self.now_micros();
        let params = Some(json!({"sentAt": sent_at}));
        let Ok(result) = peer.request_within("bridge.ping", params, Some(self.timing.ping_timeout)).await else {
            return;
        };
        let Some(echo) = result.get("sentAt").and_then(Value::as_i64) else { return };
        let now = self.now_micros();
        let latency = {
            let mut s = self.lock();
            let Some(l) = s.entry(&link_id) else { return };
            if !l.link.record_pong(echo, now) {
                return;
            }
            l.link.last_heartbeat().map_or(0, |h| h.latency_ms())
        };
        self.bus.publish(BridgeEvent::LinkHeartbeatReceived { link_id, latency_ms: latency });
    }

    /// Asks the link's window to start debugging `folder_uri`, as F5 would (SPEC-0024).
    /// Err carries the reason shown to the user.
    pub async fn start_debugging(&self, link_id: &str, folder_uri: &str) -> Result<(), String> {
        let (link_id, folder_uri) = (link_id.to_string(), folder_uri.to_string());
        self.bus.publish(BridgeEvent::DebugStartRequested { link_id: link_id.clone(), folder_uri: folder_uri.clone() });
        let peer = self.lock().entry(&link_id).filter(|l| l.link.is_live()).map(|l| l.peer.clone());
        let outcome = match peer {
            None => Err("A janela do VS Code não está mais conectada.".to_string()),
            Some(peer) => {
                let params = Some(json!({"workspaceFolder": folder_uri}));
                match peer.request_within("ide.startDebugging", params, Some(START_DEBUGGING_TIMEOUT)).await {
                    Ok(r) if r.get("started").and_then(Value::as_bool) == Some(true) => Ok(()),
                    Ok(_) => Err("O VS Code não iniciou a sessão de debug.".to_string()),
                    Err(e) if e == "timeout" => Err("O VS Code não respondeu em 10 s.".to_string()),
                    Err(e) if e.contains("-32020") => Err("A pasta não pertence a essa janela do VS Code.".to_string()),
                    Err(e) => Err(format!("O VS Code recusou o pedido ({e}).")),
                }
            }
        };
        if let Err(reason) = &outcome {
            self.bus.publish(BridgeEvent::DebugStartFailed { link_id, folder_uri, reason: reason.clone() });
        }
        outcome
    }

    pub fn current(&self) -> BridgeStatus {
        let now = self.now_micros();
        let age = |at: i64| Duration::from_micros(u64::try_from(now - at).unwrap_or(0));
        let s = self.lock();
        BridgeStatus {
            links: s
                .links
                .iter()
                .filter(|l| l.link.is_live())
                .map(|l| {
                    let hb = l.link.last_heartbeat();
                    let mut session_ids: Vec<SessionId> = l.link.session_ids().cloned().collect();
                    session_ids.sort_by(|a, b| a.0.cmp(&b.0));
                    IdeLinkInfo {
                        link_id: l.link.link_id.clone(),
                        ide_name: l.link.ide_name.clone(),
                        ide_version: l.link.ide_version.clone(),
                        workspace_folders: l.link.workspace_folders.clone(),
                        extension_version: l.link.extension_version.clone(),
                        responsive: l.link.state() == IdeLinkState::Connected,
                        silent_for: age(l.link.last_contact()),
                        last_heartbeat_age: hb.map(|h| age(h.received_at)),
                        latency_ms: hb.map(|h| h.latency_ms()),
                        session_ids,
                        session_folders: l.link.sessions().filter_map(|s| s.workspace_folder.clone()).collect(),
                    }
                })
                .collect(),
            version_issue: s.version_issue,
            recent_sessions: s.recent.iter().cloned().collect(),
        }
    }

    async fn run_link(self: Arc<Self>, incoming: IncomingChannel) {
        let IncomingChannel { channel, mut messages } = incoming;
        let link_id = {
            let mut s = self.lock();
            s.next_link_id += 1;
            let id = format!("link-{}", s.next_link_id);
            s.links.push(LinkEntry {
                link: IdeLink::new(id.clone()),
                peer: Arc::new(JsonRpcPeer::new(channel.clone())),
                channel: channel.clone(),
                last_ping: None,
            });
            id
        };
        let hello_deadline = tokio::time::sleep(HELLO_TIMEOUT);
        tokio::pin!(hello_deadline);
        let mut authenticated = false;
        loop {
            tokio::select! {
                m = messages.recv() => match m {
                    Some(Value::Object(m)) => {
                        authenticated = self.on_message(&link_id, m).await;
                    }
                    Some(_) => {}
                    None => break,
                },
                () = &mut hello_deadline, if !authenticated => channel.close().await,
            }
        }
        self.drop_link(&link_id, false);
    }

    /// Returns true once the link is authenticated.
    async fn on_message(self: &Arc<Self>, link_id: &str, m: Obj) -> bool {
        let (peer, channel, state) = {
            let mut s = self.lock();
            let Some(l) = s.entry(link_id) else { return false };
            (l.peer.clone(), l.channel.clone(), l.link.state())
        };
        if peer.handle_response(&m) {
            return state != IdeLinkState::Authenticating;
        }
        if state == IdeLinkState::Authenticating {
            return self.on_hello(link_id, &channel, &peer, &m).await;
        }
        let empty = Obj::new();
        let p = m.get("params").and_then(Value::as_object).unwrap_or(&empty);
        match m.get("method").and_then(Value::as_str) {
            Some("session.started") => self.register_session(link_id, p),
            Some("session.vmServiceAvailable") => {
                if let Some(uri) = p.get("vmServiceUri").and_then(Value::as_str) {
                    self.assign_uri(link_id, p.get("sessionId"), uri);
                }
            }
            Some("session.ended") => self.on_session_ended(link_id, p),
            _ => {
                if let Some(id) = m.get("id") {
                    channel.send(error_response(id, -32601, "Method not found"));
                }
            }
        }
        true
    }

    async fn on_hello(
        self: &Arc<Self>,
        link_id: &str,
        channel: &Arc<dyn BridgeChannel>,
        peer: &Arc<JsonRpcPeer>,
        m: &Obj,
    ) -> bool {
        let id = m.get("id").filter(|i| !i.is_null());
        let params = m.get("params").and_then(Value::as_object);
        let (Some(id), Some(params), Some("bridge.hello")) = (id, params, m.get("method").and_then(Value::as_str))
        else {
            channel.close().await;
            return false;
        };
        let parsed = (
            params.get("token").and_then(Value::as_str),
            params.get("protocolVersion").and_then(Value::as_i64),
            params.get("ide").and_then(Value::as_object),
            params.get("workspaceFolders").and_then(Value::as_array),
        );
        let (Some(token), Some(version), Some(ide), Some(folders)) = parsed else {
            channel.send(error_response(id, -32602, "Invalid params"));
            channel.close().await;
            return false;
        };
        let text = |v: Option<&Value>| match v {
            Some(Value::String(s)) => s.clone(),
            Some(Value::Null) | None => String::new(),
            Some(other) => other.to_string(),
        };
        let extension_version = params.get("extensionVersion").and_then(Value::as_str).map(str::to_string);
        let received_at = self.now_micros();
        let outcome = {
            let mut s = self.lock();
            let expected = s.token.clone();
            let Some(l) = s.entry(link_id) else { return false };
            l.link.authenticate(
                Hello {
                    token,
                    protocol_version: version,
                    ide_name: text(ide.get("name")),
                    ide_version: text(ide.get("version")),
                    workspace_folders: folders.iter().map(|f| text(Some(f))).collect(),
                    extension_version,
                    received_at,
                },
                &expected,
                BRIDGE_PROTOCOL_VERSION,
            )
        };
        match outcome {
            HelloOutcome::InvalidToken => {
                channel.send(error_response(id, -32001, "Invalid token"));
                channel.close().await;
                false
            }
            HelloOutcome::ClientOlder | HelloOutcome::ClientNewer => {
                self.lock().version_issue = if outcome == HelloOutcome::ClientOlder {
                    BridgeVersionIssue::ExtensionOutdated
                } else {
                    BridgeVersionIssue::FlaskOutdated
                };
                channel.send(error_response(id, -32002, "Incompatible protocol version"));
                channel.close().await;
                false
            }
            HelloOutcome::Accepted => {
                self.lock().version_issue = BridgeVersionIssue::None;
                channel.send(json!({"jsonrpc": "2.0", "id": id, "result": {"flaskVersion": self.flask_version}}));
                self.bus.publish(BridgeEvent::LinkEstablished { link_id: link_id.to_string() });
                // The extension answers on this same connection: sync in its own task.
                let (this, link_id, peer) = (self.clone(), link_id.to_string(), peer.clone());
                tokio::spawn(async move { this.sync_sessions(&link_id, &peer).await });
                true
            }
        }
    }

    async fn sync_sessions(&self, link_id: &str, peer: &JsonRpcPeer) {
        // A closed channel or an error answer means there is nothing to sync.
        let Ok(result) = peer.request("ide.listSessions", None).await else { return };
        for s in result.get("sessions").and_then(Value::as_array).into_iter().flatten() {
            let Some(s) = s.as_object() else { continue };
            self.register_session(link_id, s);
            if let Some(uri) = s.get("vmServiceUri").and_then(Value::as_str) {
                self.assign_uri(link_id, s.get("sessionId"), uri);
            }
        }
    }

    /// Registers a session; ignores duplicates, including ids owned by other links.
    fn register_session(&self, link_id: &str, p: &Obj) {
        let (Some(id), Some(name)) =
            (p.get("sessionId").and_then(Value::as_str), p.get("name").and_then(Value::as_str))
        else {
            return;
        };
        let folder = p.get("workspaceFolder").and_then(Value::as_str).map(str::to_string);
        let device_name =
            p.get("deviceName").and_then(Value::as_str).filter(|d| !d.trim().is_empty()).map(str::to_string);
        let sid = SessionId(id.to_string());
        let mut s = self.lock();
        if s.owners.contains_key(&sid) {
            return;
        }
        let Some(l) = s.entry(link_id) else { return };
        if !l.link.add_session(IdeDebugSession::new(sid.clone(), name.to_string(), folder.clone(), now_ms())) {
            return;
        }
        s.owners.insert(sid.clone(), link_id.to_string());
        self.bus.publish(BridgeEvent::SessionStarted {
            session_id: sid,
            name: name.to_string(),
            workspace_folder: folder,
            device_name,
        });
    }

    fn assign_uri(&self, link_id: &str, id: Option<&Value>, uri: &str) {
        let Some(id) = id.and_then(Value::as_str) else { return };
        let sid = SessionId(id.to_string());
        let mut s = self.lock();
        let Some(session) = s.entry(link_id).and_then(|l| l.link.session_mut(&sid)) else { return };
        let first_time = session.vm_service_uri().is_none();
        // A different second URI is ignored (invariant); same value is a no-op.
        if !session.assign_vm_service_uri(uri) || !first_time {
            return;
        }
        self.bus.publish(BridgeEvent::VmServiceUriReceived { session_id: sid, uri: uri.to_string() });
    }

    fn on_session_ended(&self, link_id: &str, p: &Obj) {
        let Some(id) = p.get("sessionId").and_then(Value::as_str) else { return };
        let sid = SessionId(id.to_string());
        let mut s = self.lock();
        let Some(ended) = s.entry(link_id).and_then(|l| l.link.remove_session(&sid)) else { return };
        s.end_session(ended, &self.bus);
    }

    fn drop_link(&self, link_id: &str, by_user: bool) {
        let mut s = self.lock();
        let Some(i) = s.links.iter().position(|l| l.link.link_id == link_id) else { return };
        let mut entry = s.links.remove(i);
        entry.peer.fail_all();
        let was_connected = entry.link.is_live();
        let ended = if by_user { entry.link.close_by_user() } else { entry.link.close() };
        for session in ended {
            s.end_session(session, &self.bus);
        }
        if was_connected {
            self.bus.publish(BridgeEvent::LinkLost { link_id: link_id.to_string() });
        }
    }

    fn open_location(&self, session_id: &SessionId, loc: &crate::shared_kernel::SourceLocation) {
        let peer = {
            let mut s = self.lock();
            let Some(link_id) = s.owners.get(session_id).cloned() else { return };
            s.entry(&link_id).map(|l| l.peer.clone())
        };
        let Some(peer) = peer else { return };
        let mut params = json!({"uri": loc.uri, "line": loc.line});
        if let Some(c) = loc.column {
            params["column"] = json!(c);
        }
        tokio::spawn(async move {
            let _ = peer.request("ide.openLocation", Some(params)).await; // best effort
        });
    }
}

/// Empty state with linked windows: their projects and "Executar em debug" (SPEC-0024).
#[derive(Clone, Debug, Default)]
pub struct LaunchView {
    pub projects: Vec<WorkspaceProject>,
    /// Folder asked to start; cleared when a session starts or the request fails.
    pub starting: Option<String>,
    pub error: Option<String>,
}

pub struct DebugLauncher {
    bridge: Arc<BridgeService>,
    files: Arc<dyn ProjectFiles>,
    bus: EventBus,
    view: Mutex<LaunchView>,
}

impl DebugLauncher {
    pub fn new(bridge: Arc<BridgeService>, files: Arc<dyn ProjectFiles>, bus: EventBus) -> Arc<Self> {
        Arc::new(Self { bridge, files, bus, view: Mutex::default() })
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, LaunchView> {
        self.view.lock().expect("launcher poisoned")
    }

    /// Lists again on every link or session change.
    pub fn start(self: &Arc<Self>) -> tokio::task::JoinHandle<()> {
        let (this, mut sub) = (self.clone(), self.bus.subscribe());
        tokio::spawn(async move {
            while let Some(ev) = sub.next().await {
                match as_event::<BridgeEvent>(&ev) {
                    Some(BridgeEvent::SessionStarted { .. }) => {
                        this.lock().starting = None;
                        this.refresh().await;
                    }
                    Some(
                        BridgeEvent::LinkEstablished { .. }
                        | BridgeEvent::LinkLost { .. }
                        | BridgeEvent::SessionEnded { .. },
                    ) => this.refresh().await,
                    _ => {}
                }
            }
        })
    }

    pub fn current(&self) -> LaunchView {
        self.lock().clone()
    }

    /// Reads each linked folder's `pubspec.yaml` off the UI thread.
    pub async fn refresh(&self) {
        let status = self.bridge.current();
        let files = self.files.clone();
        let projects = tokio::task::spawn_blocking(move || {
            let mut out = vec![];
            for link in &status.links {
                for folder in &link.workspace_folders {
                    let kind = classify_pubspec(files.read_pubspec(folder).as_deref());
                    out.push(WorkspaceProject::new(&link.link_id, folder, kind, &link.session_folders));
                }
            }
            out
        })
        .await
        .unwrap_or_default();
        self.lock().projects = projects;
    }

    /// "Executar em debug": the session then arrives by the normal `session.started`.
    pub async fn run(&self, link_id: &str, folder_uri: &str) {
        let allowed =
            self.lock().projects.iter().any(|p| p.link_id == link_id && p.folder_uri == folder_uri && p.can_start());
        if !allowed {
            return;
        }
        {
            let mut v = self.lock();
            v.starting = Some(folder_uri.to_string());
            v.error = None;
        }
        if let Err(reason) = self.bridge.start_debugging(link_id, folder_uri).await {
            let mut v = self.lock();
            v.starting = None;
            v.error = Some(reason);
        }
    }
}
