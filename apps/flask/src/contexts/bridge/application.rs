//! Casos de uso e portas da Bridge (SPEC-0001).
use super::domain::{BridgeEvent, Hello, HelloOutcome, IdeDebugSession, IdeLink, IdeLinkState};
use crate::shared_kernel::{EventBus, SessionId, as_event};
use async_trait::async_trait;
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::{mpsc, oneshot};

pub const BRIDGE_PROTOCOL_VERSION: i64 = 1;
const HELLO_TIMEOUT: Duration = Duration::from_secs(5);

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

#[derive(Clone, Debug)]
pub struct IdeLinkInfo {
    pub link_id: String,
    pub ide_name: String,
    pub workspace_folders: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct BridgeStatus {
    /// Connected links only.
    pub links: Vec<IdeLinkInfo>,
    /// Latest mismatch seen.
    pub version_issue: BridgeVersionIssue,
}

impl BridgeStatus {
    pub fn connected(&self) -> bool {
        !self.links.is_empty()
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
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        self.pending.lock().expect("peer poisoned").insert(id, tx);
        let mut msg = json!({"jsonrpc": "2.0", "id": id, "method": method});
        if let Some(p) = params {
            msg["params"] = p;
        }
        self.channel.send(msg);
        rx.await.unwrap_or_else(|_| Err("channel closed".into()))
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
}

#[derive(Default)]
struct State {
    token: String,
    next_link_id: u32,
    links: Vec<LinkEntry>,
    owners: HashMap<SessionId, String>, // session -> link id
    version_issue: BridgeVersionIssue,
}

impl State {
    fn entry(&mut self, link_id: &str) -> Option<&mut LinkEntry> {
        self.links.iter_mut().find(|l| l.link.link_id == link_id)
    }
}

type Obj = Map<String, Value>;

pub struct BridgeService {
    transport: Arc<dyn BridgeTransport>,
    discovery: Arc<dyn DiscoveryFileStore>,
    tokens: Arc<dyn TokenGenerator>,
    bus: EventBus,
    flask_version: String,
    state: Mutex<State>,
    tasks: Mutex<Vec<tokio::task::JoinHandle<()>>>,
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
    ) -> Arc<Self> {
        Arc::new(Self {
            transport,
            discovery,
            tokens,
            bus,
            flask_version: flask_version.to_string(),
            state: Mutex::default(),
            tasks: Mutex::default(),
        })
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().expect("bridge state poisoned")
    }

    /// Starts the transport, publishes the discovery file, begins accepting links.
    pub async fn start(self: &Arc<Self>) -> Result<(), String> {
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
        self.tasks.lock().expect("tasks poisoned").extend([accept, locations]);
        Ok(())
    }

    /// Retires the discovery file, closes links (emitting `LinkLost`/`SessionEnded`), stops the transport.
    pub async fn stop(&self) {
        self.discovery.retire().await;
        for t in self.tasks.lock().expect("tasks poisoned").drain(..) {
            t.abort();
        }
        let ids: Vec<String> = self.lock().links.iter().map(|l| l.link.link_id.clone()).collect();
        for id in ids {
            let channel = self.lock().entry(&id).map(|l| l.channel.clone());
            self.drop_link(&id);
            if let Some(c) = channel {
                c.close().await;
            }
        }
        self.transport.stop().await;
    }

    pub fn current(&self) -> BridgeStatus {
        let s = self.lock();
        BridgeStatus {
            links: s
                .links
                .iter()
                .filter(|l| l.link.state() == IdeLinkState::Connected)
                .map(|l| IdeLinkInfo {
                    link_id: l.link.link_id.clone(),
                    ide_name: l.link.ide_name.clone(),
                    workspace_folders: l.link.workspace_folders.clone(),
                })
                .collect(),
            version_issue: s.version_issue,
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
        self.drop_link(&link_id);
    }

    /// Returns true once the link is authenticated.
    async fn on_message(self: &Arc<Self>, link_id: &str, m: Obj) -> bool {
        let (peer, channel, state) = {
            let mut s = self.lock();
            let Some(l) = s.entry(link_id) else { return false };
            (l.peer.clone(), l.channel.clone(), l.link.state())
        };
        if peer.handle_response(&m) {
            return state == IdeLinkState::Connected;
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
        let sid = SessionId(id.to_string());
        let mut s = self.lock();
        if s.owners.contains_key(&sid) {
            return;
        }
        let Some(l) = s.entry(link_id) else { return };
        if !l.link.add_session(IdeDebugSession::new(sid.clone(), name.to_string(), folder.clone())) {
            return;
        }
        s.owners.insert(sid.clone(), link_id.to_string());
        self.bus.publish(BridgeEvent::SessionStarted {
            session_id: sid,
            name: name.to_string(),
            workspace_folder: folder,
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
        if s.entry(link_id).and_then(|l| l.link.remove_session(&sid)).is_none() {
            return;
        }
        s.owners.remove(&sid);
        self.bus.publish(BridgeEvent::SessionEnded { session_id: sid });
    }

    fn drop_link(&self, link_id: &str) {
        let mut s = self.lock();
        let Some(i) = s.links.iter().position(|l| l.link.link_id == link_id) else { return };
        let mut entry = s.links.remove(i);
        entry.peer.fail_all();
        let was_connected = entry.link.state() == IdeLinkState::Connected;
        for ended in entry.link.close() {
            s.owners.remove(&ended.session_id);
            self.bus.publish(BridgeEvent::SessionEnded { session_id: ended.session_id });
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
