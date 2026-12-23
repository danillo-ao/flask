//! Cliente do VM Service (anticorruption layer). Único lugar que fala o
//! protocolo JSON-RPC do VM; o resto do app vê só as portas de `application`.
use super::application::{
    StreamEvent, VmCallError, VmChannel, VmHandshake, VmIsolateEvent, VmIsolateProbe, VmServiceConnection,
    VmServiceConnectionError, VmServiceGateway,
};
use super::domain::DEBUG_EXTENSION;
use crate::shared_kernel::IsolateRef;
use async_trait::async_trait;
use futures_util::{SinkExt, StreamExt};
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use tokio::sync::{broadcast, mpsc, oneshot, watch};
use tokio::task::JoinHandle;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;

/// Largest VM Service reply accepted. `getCpuSamples` carries the whole function table
/// (about 17 MiB for a small Flutter app in debug), above tungstenite's 16 MiB frame default.
pub const MAX_VM_MESSAGE_BYTES: usize = 512 << 20;

/// VM Service methods Flask never calls (SPEC-0002 sections 7 and 9).
/// Execution control belongs to the IDE.
pub const FORBIDDEN_VM_SERVICE_METHODS: &[&str] = &[
    "pause",
    "resume",
    "addBreakpoint",
    "addBreakpointWithScriptUri",
    "addBreakpointAtEntry",
    "removeBreakpoint",
    "setBreakpointState",
    "setExceptionPauseMode",
    "setIsolatePauseMode",
    "kill",
    "reloadSources",
    "requestHeapSnapshot",
];

pub fn assert_vm_service_method_allowed(method: &str) -> Result<(), VmCallError> {
    if FORBIDDEN_VM_SERVICE_METHODS.contains(&method) {
        return Err(VmCallError::Forbidden(method.to_string()));
    }
    Ok(())
}

type Pending = Mutex<HashMap<String, oneshot::Sender<Result<Value, VmCallError>>>>;
type MethodObserver = Arc<dyn Fn(&str) + Send + Sync>;

struct Inner {
    out: mpsc::UnboundedSender<Message>,
    pending: Pending,
    next_id: AtomicU64,
    events: broadcast::Sender<StreamEvent>,
    isolate_events: broadcast::Sender<VmIsolateEvent>,
    closed: watch::Sender<bool>,
    on_method: Option<MethodObserver>,
}

impl Inner {
    async fn call(&self, method: &str, params: Map<String, Value>) -> Result<Value, VmCallError> {
        assert_vm_service_method_allowed(method)?;
        if *self.closed.borrow() {
            return Err(VmCallError::Closed);
        }
        let id = self.next_id.fetch_add(1, Ordering::Relaxed).to_string();
        let (tx, rx) = oneshot::channel();
        self.pending.lock().expect("pending poisoned").insert(id.clone(), tx);
        if let Some(observer) = &self.on_method {
            observer(method);
        }
        let frame = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
        if self.out.send(Message::text(frame.to_string())).is_err() {
            self.pending.lock().expect("pending poisoned").remove(&id);
            return Err(VmCallError::Closed);
        }
        rx.await.unwrap_or(Err(VmCallError::Closed))
    }

    fn on_message(&self, text: &str) {
        // A full widget tree (SPEC-0009) nests deeper than serde_json's default limit of 128.
        let mut de = serde_json::Deserializer::from_str(text);
        de.disable_recursion_limit();
        let Ok(Value::Object(m)) = <Value as serde::Deserialize>::deserialize(&mut de) else { return };
        if let Some(Value::String(method)) = m.get("method") {
            if method == "streamNotify" {
                let p = &m["params"];
                if let (Some(stream), Some(event)) = (p["streamId"].as_str(), p.get("event")) {
                    let _ = self.events.send(StreamEvent { stream: stream.into(), event: event.clone() });
                }
            }
            return;
        }
        let Some(id) = m.get("id").and_then(Value::as_str) else { return };
        let Some(tx) = self.pending.lock().expect("pending poisoned").remove(id) else { return };
        let _ = tx.send(match m.get("error") {
            Some(e) => Err(VmCallError::Rpc {
                code: e["code"].as_i64().unwrap_or(0),
                message: e["message"].as_str().unwrap_or("").to_string(),
                details: e["data"]["details"].as_str().map(str::to_string),
            }),
            None => Ok(m.get("result").cloned().unwrap_or(Value::Null)),
        });
    }

    fn mark_closed(&self) {
        self.closed.send_replace(true);
        for (_, tx) in self.pending.lock().expect("pending poisoned").drain() {
            let _ = tx.send(Err(VmCallError::Closed));
        }
    }
}

/// One VM Service connection per session, shared by all tools.
pub struct VmServiceClient {
    inner: Arc<Inner>,
    tasks: Vec<JoinHandle<()>>,
}

impl Drop for VmServiceClient {
    fn drop(&mut self) {
        for t in &self.tasks {
            t.abort();
        }
        self.inner.mark_closed();
    }
}

fn isolate_ref(v: &Value) -> Option<IsolateRef> {
    Some(IsolateRef { id: v["id"].as_str()?.to_string(), name: v["name"].as_str().unwrap_or("").to_string() })
}

impl VmServiceClient {
    /// Opens the socket. `on_method` observes every outgoing method name
    /// (after the guard accepted it); used by tests.
    pub async fn open(uri: &str, on_method: Option<MethodObserver>) -> Result<Self, String> {
        let config = WebSocketConfig::default()
            .max_message_size(Some(MAX_VM_MESSAGE_BYTES))
            .max_frame_size(Some(MAX_VM_MESSAGE_BYTES));
        let (socket, _) =
            tokio_tungstenite::connect_async_with_config(uri, Some(config), false).await.map_err(|e| e.to_string())?;
        let (mut sink, mut stream) = socket.split();
        let (out, mut out_rx) = mpsc::unbounded_channel::<Message>();
        let inner = Arc::new(Inner {
            out,
            pending: Mutex::default(),
            next_id: AtomicU64::new(1),
            events: broadcast::channel(4096).0,
            isolate_events: broadcast::channel(256).0,
            closed: watch::channel(false).0,
            on_method,
        });
        let writer = tokio::spawn(async move {
            while let Some(m) = out_rx.recv().await {
                if sink.send(m).await.is_err() {
                    break;
                }
            }
            let _ = sink.close().await;
        });
        let reader = {
            let inner = inner.clone();
            tokio::spawn(async move {
                while let Some(msg) = stream.next().await {
                    match msg {
                        Ok(Message::Text(t)) => inner.on_message(&t),
                        Ok(Message::Binary(b)) => inner.on_message(&String::from_utf8_lossy(&b)),
                        Ok(Message::Close(_)) => break,
                        Ok(_) => {}
                        Err(e) => {
                            eprintln!("Flask perdeu a conexão com o VM Service: {e}");
                            break;
                        }
                    }
                }
                inner.mark_closed();
            })
        };
        let translator = tokio::spawn(translate_isolate_events(inner.clone()));
        Ok(Self { inner, tasks: vec![writer, reader, translator] })
    }

    /// Handshake steps 2-4.
    pub async fn handshake(&self) -> Result<VmHandshake, VmCallError> {
        let version = self.inner.call("getVersion", Map::new()).await?;
        let vm = self.inner.call("getVM", Map::new()).await?;
        self.listen_stream("Isolate").await?;
        Ok(VmHandshake {
            protocol_version: format!("{}.{}", version["major"], version["minor"]),
            isolates: vm["isolates"].as_array().map_or_else(Vec::new, |a| a.iter().filter_map(isolate_ref).collect()),
            operating_system: vm["operatingSystem"].as_str().map(str::to_string),
            dart_version: vm["version"].as_str().map(str::to_string),
        })
    }
}

/// Turns raw `Isolate` stream events into [`VmIsolateEvent`]s.
async fn translate_isolate_events(inner: Arc<Inner>) {
    let mut rx = inner.events.subscribe();
    loop {
        let ev = match rx.recv().await {
            Ok(e) if e.stream == "Isolate" => e.event,
            Ok(_) | Err(broadcast::error::RecvError::Lagged(_)) => continue,
            Err(broadcast::error::RecvError::Closed) => return,
        };
        let iso = ev.get("isolate").and_then(isolate_ref);
        match (ev["kind"].as_str(), iso) {
            (Some("IsolateStart"), Some(i)) => {
                let _ = inner.isolate_events.send(VmIsolateEvent::Started(i));
            }
            (Some("IsolateExit"), Some(i)) => {
                let _ = inner.isolate_events.send(VmIsolateEvent::Exited(i.id));
            }
            (Some("IsolateReload"), Some(i)) => {
                let _ = inner.isolate_events.send(VmIsolateEvent::Reloaded(i));
            }
            (Some("ServiceExtensionAdded"), Some(i)) => {
                if let Some(extension) = ev["extensionRPC"].as_str() {
                    let ext = VmIsolateEvent::ExtensionAdded { isolate_id: i.id, extension: extension.into() };
                    let _ = inner.isolate_events.send(ext);
                }
            }
            (Some("IsolateReload"), None) => {
                // Newer VMs report reloads per isolate group, not per isolate.
                let group = ev["isolateGroup"]["id"].as_str().map(str::to_string);
                let Ok(vm) = inner.call("getVM", Map::new()).await else { continue };
                for i in vm["isolates"].as_array().into_iter().flatten() {
                    if let Some(r) = isolate_ref(i).filter(|_| i["isolateGroupId"].as_str() == group.as_deref()) {
                        let _ = inner.isolate_events.send(VmIsolateEvent::Reloaded(r));
                    }
                }
            }
            _ => {}
        }
    }
}

const STREAM_ALREADY_SUBSCRIBED: i64 = 103;

#[async_trait]
impl VmChannel for VmServiceClient {
    async fn listen_stream(&self, stream: &str) -> Result<(), VmCallError> {
        let params = json!({"streamId": stream}).as_object().cloned().unwrap_or_default();
        match self.inner.call("streamListen", params).await {
            Err(VmCallError::Rpc { code: STREAM_ALREADY_SUBSCRIBED, .. }) | Ok(_) => Ok(()),
            Err(e) => Err(e),
        }
    }

    fn events(&self) -> broadcast::Receiver<StreamEvent> {
        self.inner.events.subscribe()
    }

    async fn call(&self, method: &str, params: Map<String, Value>) -> Result<Value, VmCallError> {
        self.inner.call(method, params).await
    }
}

#[async_trait]
impl VmServiceConnection for VmServiceClient {
    fn isolate_events(&self) -> broadcast::Receiver<VmIsolateEvent> {
        self.inner.isolate_events.subscribe()
    }

    async fn closed(&self) {
        let mut rx = self.inner.closed.subscribe();
        let _ = rx.wait_for(|c| *c).await;
    }

    async fn probe_isolate(&self, isolate_id: &str) -> Result<VmIsolateProbe, VmServiceConnectionError> {
        let params = json!({"isolateId": isolate_id}).as_object().cloned().unwrap_or_default();
        let iso = self.inner.call("getIsolate", params).await.map_err(|e| VmServiceConnectionError(e.to_string()))?;
        Ok(VmIsolateProbe {
            runnable: iso["runnable"].as_bool().unwrap_or(false),
            debug_service_extensions: iso["extensionRPCs"]
                .as_array()
                .is_some_and(|a| a.iter().any(|v| v == DEBUG_EXTENSION)),
        })
    }

    async fn close(&self) {
        let _ = self.inner.out.send(Message::Close(None));
        self.inner.mark_closed();
    }
}

#[derive(Default)]
pub struct VmServiceGatewayImpl {
    /// Observes every outgoing VM Service method (tests).
    pub on_method: Option<MethodObserver>,
}

#[async_trait]
impl VmServiceGateway for VmServiceGatewayImpl {
    async fn connect(
        &self,
        uri: &str,
    ) -> Result<(Arc<dyn VmServiceConnection>, VmHandshake), VmServiceConnectionError> {
        let fail = |e: String| VmServiceConnectionError(format!("Falha ao conectar no VM Service: {e}"));
        let client = VmServiceClient::open(uri, self.on_method.clone()).await.map_err(fail)?;
        let hs = client.handshake().await.map_err(|e| fail(e.to_string()))?;
        Ok((Arc::new(client), hs))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forbidden_methods_are_refused_before_anything_is_sent() {
        for m in FORBIDDEN_VM_SERVICE_METHODS {
            assert_eq!(assert_vm_service_method_allowed(m), Err(VmCallError::Forbidden((*m).into())));
        }
        assert!(assert_vm_service_method_allowed("getVM").is_ok());
    }
}
