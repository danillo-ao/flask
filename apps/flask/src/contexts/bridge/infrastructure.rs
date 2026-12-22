//! Adaptadores da Bridge: servidor WebSocket, arquivo de descoberta e token.
use super::application::{
    BridgeChannel, BridgeTransport, DiscoveryFileStore, IncomingChannel, ProjectFiles, TokenGenerator,
};
use async_trait::async_trait;
use base64::Engine;
use futures_util::{SinkExt, StreamExt};
use serde_json::Value;
use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tokio::net::TcpListener;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::handshake::server::{ErrorResponse, Request, Response};
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;
use tokio_tungstenite::tungstenite::protocol::{CloseFrame, WebSocketConfig};

pub const MAX_FRAME_BYTES: usize = 1_048_576;

#[derive(Default)]
pub struct WebSocketBridgeTransport {
    tasks: Mutex<Vec<JoinHandle<()>>>,
}

fn reject(status: u16) -> ErrorResponse {
    let mut r = ErrorResponse::new(None);
    *r.status_mut() = status.try_into().unwrap_or_default();
    r
}

/// Path must be `/bridge` and a browser `Origin` is refused (SPEC-0001).
fn check_request(req: &Request, resp: Response) -> Result<Response, ErrorResponse> {
    if req.uri().path() != "/bridge" {
        return Err(reject(404));
    }
    if req.headers().contains_key("origin") {
        return Err(reject(403));
    }
    Ok(resp)
}

#[async_trait]
impl BridgeTransport for WebSocketBridgeTransport {
    async fn start(&self) -> Result<(u16, mpsc::UnboundedReceiver<IncomingChannel>), String> {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.map_err(|e| e.to_string())?;
        let port = listener.local_addr().map_err(|e| e.to_string())?.port();
        let (tx, rx) = mpsc::unbounded_channel();
        let accept = tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                let tx = tx.clone();
                tokio::spawn(async move {
                    let config = WebSocketConfig::default()
                        .max_message_size(Some(MAX_FRAME_BYTES))
                        .max_frame_size(Some(MAX_FRAME_BYTES));
                    let Ok(ws) =
                        tokio_tungstenite::accept_hdr_async_with_config(stream, check_request, Some(config)).await
                    else {
                        return;
                    };
                    let _ = tx.send(SocketChannel::spawn(ws));
                });
            }
        });
        self.tasks.lock().expect("tasks poisoned").push(accept);
        Ok((port, rx))
    }

    async fn stop(&self) {
        for t in self.tasks.lock().expect("tasks poisoned").drain(..) {
            t.abort();
        }
    }
}

enum Outgoing {
    Text(String),
    Close(CloseCode),
}

struct SocketChannel {
    out: mpsc::UnboundedSender<Outgoing>,
}

impl SocketChannel {
    fn spawn(ws: tokio_tungstenite::WebSocketStream<tokio::net::TcpStream>) -> IncomingChannel {
        let (mut sink, mut stream) = ws.split();
        let (out, mut out_rx) = mpsc::unbounded_channel::<Outgoing>();
        let (msg_tx, msg_rx) = mpsc::unbounded_channel::<Value>();
        let closer = out.clone();
        tokio::spawn(async move {
            while let Some(Ok(frame)) = stream.next().await {
                match frame {
                    Message::Text(t) => match serde_json::from_str::<Value>(&t) {
                        Ok(v @ Value::Object(_)) => {
                            let _ = msg_tx.send(v);
                        }
                        // Malformed JSON and batches are policy violations.
                        _ => {
                            let _ = closer.send(Outgoing::Close(CloseCode::Policy));
                            break;
                        }
                    },
                    Message::Binary(_) => {
                        let _ = closer.send(Outgoing::Close(CloseCode::Policy));
                        break;
                    }
                    Message::Close(_) => break,
                    _ => {}
                }
            }
            // dropping `msg_tx` ends the message stream
        });
        tokio::spawn(async move {
            while let Some(o) = out_rx.recv().await {
                let (msg, last) = match o {
                    Outgoing::Text(t) => (Message::text(t), false),
                    Outgoing::Close(code) => (Message::Close(Some(CloseFrame { code, reason: "".into() })), true),
                };
                if sink.send(msg).await.is_err() || last {
                    break;
                }
            }
            let _ = sink.close().await;
        });
        IncomingChannel { channel: Arc::new(Self { out }), messages: msg_rx }
    }
}

#[async_trait]
impl BridgeChannel for SocketChannel {
    fn send(&self, message: Value) {
        let _ = self.out.send(Outgoing::Text(message.to_string()));
    }

    async fn close(&self) {
        let _ = self.out.send(Outgoing::Close(CloseCode::Normal));
    }

    async fn close_by_user(&self) {
        let _ = self.out.send(Outgoing::Close(CloseCode::from(4000)));
    }
}

/// `~/Library/Application Support/Flask/bridge.json`
pub struct FileDiscoveryStore {
    dir: PathBuf,
}

impl FileDiscoveryStore {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    pub fn default_dir() -> Result<PathBuf, String> {
        let home = std::env::var("HOME").ok().filter(|h| !h.is_empty()).ok_or("HOME is not set")?;
        Ok(PathBuf::from(home).join("Library/Application Support/Flask"))
    }

    fn file(&self) -> PathBuf {
        self.dir.join("bridge.json")
    }
}

#[async_trait]
impl DiscoveryFileStore for FileDiscoveryStore {
    async fn publish(&self, protocol_version: i64, port: u16, token: &str) -> Result<(), String> {
        let pid = std::process::id();
        let body = serde_json::json!({"protocolVersion": protocol_version, "port": port, "token": token, "pid": pid});
        let (dir, file) = (self.dir.clone(), self.file());
        tokio::task::spawn_blocking(move || -> std::io::Result<()> {
            std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&dir)?;
            // The temp file is created 0600 before any content is written, then renamed atomically.
            let tmp = dir.join(format!("bridge.json.{pid}.tmp"));
            let mut f = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&tmp)?;
            f.write_all(body.to_string().as_bytes())?;
            f.sync_all()?;
            std::fs::rename(tmp, file)
        })
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
    }

    async fn retire(&self) {
        let file = self.file();
        let _ = tokio::task::spawn_blocking(move || {
            // Missing or corrupt file: nothing of ours to remove.
            let Ok(text) = std::fs::read_to_string(&file) else { return };
            let Ok(v) = serde_json::from_str::<Value>(&text) else { return };
            if v["pid"].as_u64() == Some(u64::from(std::process::id())) {
                let _ = std::fs::remove_file(&file);
            }
        })
        .await;
    }
}

/// Reads `pubspec.yaml` from local `file:` folders; never writes (SPEC-0024).
pub struct LocalProjectFiles;

impl ProjectFiles for LocalProjectFiles {
    fn read_pubspec(&self, folder_uri: &str) -> Option<String> {
        let url = url::Url::parse(folder_uri).ok().filter(|u| u.scheme() == "file")?;
        std::fs::read_to_string(url.to_file_path().ok()?.join("pubspec.yaml")).ok()
    }
}

pub struct SecureTokenGenerator;

impl TokenGenerator for SecureTokenGenerator {
    fn generate(&self) -> String {
        let mut bytes = [0_u8; 32];
        getrandom::fill(&mut bytes).expect("OS randomness unavailable");
        base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
    }
}
