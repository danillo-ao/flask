//! Utilitários de teste: um VM Service falso, em processo, e `wait_until`.
#![allow(dead_code)]
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use std::future::Future;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::net::TcpListener;
use tokio::sync::broadcast;
use tokio_tungstenite::tungstenite::Message;

pub type Custom = Box<dyn Fn(&str, &Value) -> Option<Result<Value, (i64, String)>> + Send + Sync>;

pub struct VmState {
    pub isolates: Vec<Value>,
    pub extension_rpcs: Vec<String>,
    pub calls: Vec<(String, Value)>,
    pub custom: Option<Custom>,
}

/// A VM Service on 127.0.0.1 that answers the handshake and records every call.
pub struct FakeVm {
    pub uri: String,
    pub state: Arc<Mutex<VmState>>,
    out: broadcast::Sender<Option<String>>, // None = close every connection
}

pub fn isolate(id: &str, name: &str) -> Value {
    json!({"type": "@Isolate", "id": id, "name": name, "isolateGroupId": "g1"})
}

impl FakeVm {
    pub async fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let state = Arc::new(Mutex::new(VmState {
            isolates: vec![isolate("isolates/1", "main")],
            extension_rpcs: vec!["ext.flutter.debugPaint".into()],
            calls: vec![],
            custom: None,
        }));
        let (out, _) = broadcast::channel(256);
        let (st, tx) = (state.clone(), out.clone());
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                let (st, mut rx) = (st.clone(), tx.subscribe());
                tokio::spawn(async move {
                    let Ok(ws) = tokio_tungstenite::accept_async(stream).await else { return };
                    let (mut sink, mut source) = ws.split();
                    loop {
                        tokio::select! {
                            msg = source.next() => {
                                let Some(Ok(Message::Text(t))) = msg else { break };
                                let m: Value = serde_json::from_str(&t).unwrap();
                                let (method, params) = (m["method"].as_str().unwrap_or("").to_string(), m["params"].clone());
                                let reply = answer(&st, &method, &params);
                                let body = match reply {
                                    Ok(r) => json!({"jsonrpc": "2.0", "id": m["id"], "result": r}),
                                    Err((code, message)) => json!({"jsonrpc": "2.0", "id": m["id"], "error": {"code": code, "message": message, "data": {"details": message}}}),
                                };
                                if sink.send(Message::text(body.to_string())).await.is_err() { break; }
                            }
                            push = rx.recv() => match push {
                                Ok(Some(text)) => { if sink.send(Message::text(text)).await.is_err() { break; } }
                                Ok(None) | Err(broadcast::error::RecvError::Closed) => { let _ = sink.close().await; break; }
                                Err(_) => {}
                            },
                        }
                    }
                });
            }
        });
        Self { uri: format!("http://127.0.0.1:{port}/tok=/"), state, out }
    }

    pub fn push_event(&self, stream: &str, event: Value) {
        let m = json!({"jsonrpc": "2.0", "method": "streamNotify", "params": {"streamId": stream, "event": event}});
        let _ = self.out.send(Some(m.to_string()));
    }

    pub fn close_connections(&self) {
        let _ = self.out.send(None);
    }

    pub fn set_custom(&self, f: impl Fn(&str, &Value) -> Option<Result<Value, (i64, String)>> + Send + Sync + 'static) {
        self.state.lock().unwrap().custom = Some(Box::new(f));
    }

    pub fn methods(&self) -> Vec<String> {
        self.state.lock().unwrap().calls.iter().map(|(m, _)| m.clone()).collect()
    }

    pub fn calls_of(&self, method: &str) -> Vec<Value> {
        self.state.lock().unwrap().calls.iter().filter(|(m, _)| m == method).map(|(_, p)| p.clone()).collect()
    }
}

fn answer(st: &Mutex<VmState>, method: &str, params: &Value) -> Result<Value, (i64, String)> {
    let mut s = st.lock().unwrap();
    s.calls.push((method.to_string(), params.clone()));
    if let Some(r) = s.custom.as_ref().and_then(|c| c(method, params)) {
        return r;
    }
    match method {
        "getVersion" => Ok(json!({"type": "Version", "major": 4, "minor": 0})),
        "getVM" => Ok(json!({"type": "VM", "isolates": s.isolates, "systemIsolates": []})),
        "streamListen" => Ok(json!({"type": "Success"})),
        "getIsolate" => Ok(
            json!({"type": "Isolate", "runnable": true, "extensionRPCs": s.extension_rpcs, "rootLib": {"id": "libraries/1"}}),
        ),
        _ => Err((-32601, "Method not found".into())),
    }
}

/// Polls `cond` every 10 ms for up to 3 s.
pub async fn wait_until<F, Fut>(what: &str, mut cond: F)
where
    F: FnMut() -> Fut,
    Fut: Future<Output = bool>,
{
    for _ in 0..300 {
        if cond().await {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("timeout waiting for: {what}");
}
