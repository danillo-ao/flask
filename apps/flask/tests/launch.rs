//! SPEC-0024: iniciar o app em debug pelo VS Code, com WebSocket real e pastas reais.
mod support;

use flask::contexts::bridge::application::{BRIDGE_PROTOCOL_VERSION, BridgeService, BridgeTiming, DebugLauncher};
use flask::contexts::bridge::domain::ProjectKind;
use flask::contexts::bridge::infrastructure::{
    FileDiscoveryStore, LocalProjectFiles, SecureTokenGenerator, WebSocketBridgeTransport,
};
use flask::contexts::session::application::{SessionService, SessionStatus};
use flask::contexts::session::infrastructure::{FORBIDDEN_VM_SERVICE_METHODS, VmServiceGatewayImpl};
use flask::shared_kernel::EventBus;
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use support::{FakeVm, wait_until};
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream};

type Ws = WebSocketStream<MaybeTlsStream<TcpStream>>;

fn temp_dir(tag: &str) -> PathBuf {
    static SEQ: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let seq = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let d = std::env::temp_dir().join(format!("flask-launch-{tag}-{}-{seq}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// A workspace with a Flutter app, a Dart package and a folder without pubspec.
struct Workspace {
    flutter: String,
    dart: String,
    plain: String,
    root: PathBuf,
}

fn uri(p: &Path) -> String {
    url::Url::from_directory_path(p).unwrap().as_str().trim_end_matches('/').to_string()
}

fn workspace() -> Workspace {
    let root = temp_dir("ws");
    let (f, d, p) = (root.join("app"), root.join("pkg"), root.join("docs"));
    for dir in [&f, &d, &p] {
        std::fs::create_dir_all(dir).unwrap();
    }
    std::fs::write(f.join("pubspec.yaml"), "name: app\ndependencies:\n  flutter:\n    sdk: flutter\n").unwrap();
    std::fs::write(d.join("pubspec.yaml"), "name: pkg\ndependencies:\n  args: ^2.0.0\n").unwrap();
    Workspace { flutter: uri(&f), dart: uri(&d), plain: uri(&p), root }
}

/// Every file under `dir` with its bytes, to prove nothing was written.
fn snapshot(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut out = vec![];
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            out.extend(snapshot(&p));
        } else {
            out.push((p.clone(), std::fs::read(&p).unwrap()));
        }
    }
    out.sort();
    out
}

struct Rig {
    launcher: Arc<DebugLauncher>,
    sessions: Arc<SessionService>,
    dir: PathBuf,
}

async fn rig() -> Rig {
    let (bus, dir) = (EventBus::default(), temp_dir("disc"));
    let sessions = SessionService::new(Arc::new(VmServiceGatewayImpl::default()), bus.clone(), Duration::from_secs(5));
    let bridge = BridgeService::new(
        Arc::new(WebSocketBridgeTransport::default()),
        Arc::new(FileDiscoveryStore::new(dir.clone())),
        Arc::new(SecureTokenGenerator),
        bus.clone(),
        "test",
        BridgeTiming::default(),
    );
    let launcher = DebugLauncher::new(bridge.clone(), Arc::new(LocalProjectFiles), bus);
    sessions.start();
    launcher.start();
    bridge.start().await.unwrap();
    Rig { launcher, sessions, dir }
}

async fn send(ws: &mut Ws, v: Value) {
    ws.send(Message::text(v.to_string())).await.unwrap();
}

async fn recv(ws: &mut Ws) -> Value {
    match tokio::time::timeout(Duration::from_secs(3), ws.next()).await.expect("timeout") {
        Some(Ok(Message::Text(t))) => serde_json::from_str(&t).unwrap(),
        other => panic!("expected text frame, got {other:?}"),
    }
}

impl Rig {
    /// A window with `folders`, already running `sessions`.
    async fn window(&self, folders: &[&str], sessions: Value) -> Ws {
        let info: Value =
            serde_json::from_str(&std::fs::read_to_string(self.dir.join("bridge.json")).unwrap()).unwrap();
        let port = info["port"].as_u64().unwrap();
        let mut ws = tokio_tungstenite::connect_async(format!("ws://127.0.0.1:{port}/bridge")).await.unwrap().0;
        send(
            &mut ws,
            json!({"jsonrpc": "2.0", "id": 1, "method": "bridge.hello", "params": {
            "token": info["token"], "protocolVersion": BRIDGE_PROTOCOL_VERSION,
            "ide": {"name": "VS Code", "version": "1"}, "workspaceFolders": folders}}),
        )
        .await;
        recv(&mut ws).await;
        let req = recv(&mut ws).await;
        assert_eq!(req["method"], "ide.listSessions");
        send(&mut ws, json!({"jsonrpc": "2.0", "id": req["id"], "result": {"sessions": sessions}})).await;
        ws
    }

    async fn wait_projects(&self, n: usize) {
        wait_until("projects", || async { self.launcher.current().projects.len() == n }).await;
    }

    fn kind(&self, folder: &str) -> (ProjectKind, bool) {
        let v = self.launcher.current();
        let p = v.projects.iter().find(|p| p.folder_uri == folder).unwrap();
        (p.kind, p.running)
    }
}

#[tokio::test]
async fn spec_0024_ca_01_folders_are_listed_as_flutter_dart_or_other() {
    let (r, w) = (rig().await, workspace());
    let _ws = r.window(&[&w.flutter, &w.dart, &w.plain, "vscode-remote://ssh/x"], json!([])).await;
    r.wait_projects(4).await;
    assert_eq!(r.kind(&w.flutter).0, ProjectKind::Flutter);
    assert_eq!(r.kind(&w.dart).0, ProjectKind::Dart);
    assert_eq!(r.kind(&w.plain).0, ProjectKind::Other);
    assert_eq!(r.kind("vscode-remote://ssh/x").0, ProjectKind::Other);
}

#[tokio::test]
async fn spec_0024_ca_02_project_with_a_session_is_running_and_cannot_start() {
    let (r, w) = (rig().await, workspace());
    let _ws = r.window(&[&w.flutter], json!([{"sessionId": "s", "name": "app", "workspaceFolder": w.flutter}])).await;
    wait_until("running", || async { r.launcher.current().projects.first().is_some_and(|p| p.running) }).await;
    assert!(!r.launcher.current().projects[0].can_start());
}

#[tokio::test]
async fn spec_0024_ca_03_run_sends_start_debugging_to_the_window_that_owns_the_folder() {
    let (r, w) = (rig().await, workspace());
    let mut other = r.window(&[&w.dart], json!([])).await;
    let mut owner = r.window(&[&w.flutter], json!([])).await;
    r.wait_projects(2).await;
    let link = r.launcher.current().projects.iter().find(|p| p.folder_uri == w.flutter).unwrap().link_id.clone();
    let launcher = r.launcher.clone();
    let folder = w.flutter.clone();
    tokio::spawn(async move { launcher.run(&link, &folder).await });
    let req = recv(&mut owner).await;
    assert_eq!(
        (req["method"].as_str(), req["params"]["workspaceFolder"].as_str()),
        (Some("ide.startDebugging"), Some(w.flutter.as_str()))
    );
    wait_until("starting", || async { r.launcher.current().starting.is_some() }).await;
    assert!(tokio::time::timeout(Duration::from_millis(300), other.next()).await.is_err(), "other window stays silent");
}

#[tokio::test]
async fn spec_0024_ca_06_started_false_or_error_shows_the_failure_and_frees_the_button() {
    let (r, w) = (rig().await, workspace());
    let mut ws = r.window(&[&w.flutter], json!([])).await;
    r.wait_projects(1).await;
    let link = r.launcher.current().projects[0].link_id.clone();
    for answer in [json!({"result": {"started": false}}), json!({"error": {"code": -32020, "message": "not here"}})] {
        let (launcher, link, folder) = (r.launcher.clone(), link.clone(), w.flutter.clone());
        let run = tokio::spawn(async move { launcher.run(&link, &folder).await });
        let req = recv(&mut ws).await;
        let mut reply = json!({"jsonrpc": "2.0", "id": req["id"]});
        reply.as_object_mut().unwrap().extend(answer.as_object().unwrap().clone());
        send(&mut ws, reply).await;
        run.await.unwrap();
        let v = r.launcher.current();
        assert!(v.error.is_some() && v.starting.is_none(), "{v:?}");
        assert!(v.projects[0].can_start());
    }
}

#[tokio::test]
async fn spec_0024_ca_08_full_cycle_calls_no_forbidden_method_and_writes_no_project_file() {
    let (r, w) = (rig().await, workspace());
    let before = snapshot(&w.root);
    let vm = FakeVm::start().await;
    let mut ws = r.window(&[&w.flutter], json!([])).await;
    r.wait_projects(1).await;
    let link = r.launcher.current().projects[0].link_id.clone();
    let (launcher, folder) = (r.launcher.clone(), w.flutter.clone());
    let run = tokio::spawn(async move { launcher.run(&link, &folder).await });
    let req = recv(&mut ws).await;
    send(&mut ws, json!({"jsonrpc": "2.0", "id": req["id"], "result": {"started": true}})).await;
    run.await.unwrap();
    // VS Code starts the session as on F5; Flask attaches through the normal flow.
    send(&mut ws, json!({"jsonrpc": "2.0", "method": "session.started", "params": {"sessionId": "s", "name": "app", "workspaceFolder": w.flutter}})).await;
    send(&mut ws, json!({"jsonrpc": "2.0", "method": "session.vmServiceAvailable", "params": {"sessionId": "s", "vmServiceUri": vm.uri}})).await;
    wait_until("attached", || async { !vm.methods().is_empty() && r.launcher.current().starting.is_none() }).await;
    assert!(r.launcher.current().projects[0].running);
    send(&mut ws, json!({"jsonrpc": "2.0", "method": "session.ended", "params": {"sessionId": "s"}})).await;
    wait_until("ended", || async {
        r.sessions.current().sessions.iter().all(|s| s.id.0 != "s" || s.status == SessionStatus::Disconnected)
    })
    .await;
    let methods = vm.methods();
    assert!(methods.iter().all(|m| !FORBIDDEN_VM_SERVICE_METHODS.contains(&m.as_str())), "{methods:?}");
    assert_eq!(snapshot(&w.root), before);
}
