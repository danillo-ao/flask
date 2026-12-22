//! SPEC-0001: bridge com a extensão do VS Code, com transporte WebSocket real.
mod support;

use flask::contexts::bridge::application::{BRIDGE_PROTOCOL_VERSION, BridgeService, BridgeTiming, BridgeVersionIssue};
use flask::contexts::bridge::infrastructure::{FileDiscoveryStore, SecureTokenGenerator, WebSocketBridgeTransport};
use flask::contexts::bridge::public::BridgeEvent;
use flask::shared_kernel::{EventBus, SessionId, SourceLocation};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use support::wait_until;
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream};

type Ws = WebSocketStream<MaybeTlsStream<TcpStream>>;

struct Rig {
    bus: EventBus,
    svc: Arc<BridgeService>,
    dir: PathBuf,
    events: Arc<Mutex<Vec<BridgeEvent>>>,
}

fn temp_dir() -> PathBuf {
    // The clock alone collides: macOS gives microsecond resolution and tests run in parallel.
    static SEQ: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let seq = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let n = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    std::env::temp_dir().join(format!("flask-bridge-test-{}-{n}-{seq}", std::process::id()))
}

async fn rig() -> Rig {
    rig_with(BridgeTiming::default()).await
}

async fn rig_with(timing: BridgeTiming) -> Rig {
    let (bus, dir) = (EventBus::default(), temp_dir());
    let events = Arc::new(Mutex::new(vec![]));
    let (mut sub, sink) = (bus.subscribe(), events.clone());
    tokio::spawn(async move {
        while let Some(e) = sub.next().await {
            if let Some(b) = e.downcast_ref::<BridgeEvent>() {
                sink.lock().unwrap().push(b.clone());
            }
        }
    });
    let svc = BridgeService::new(
        Arc::new(WebSocketBridgeTransport::default()),
        Arc::new(FileDiscoveryStore::new(dir.clone())),
        Arc::new(SecureTokenGenerator),
        bus.clone(),
        "test",
        timing,
    );
    svc.start().await.unwrap();
    Rig { bus, svc, dir, events }
}

impl Rig {
    fn info(&self) -> Value {
        serde_json::from_str(&std::fs::read_to_string(self.dir.join("bridge.json")).unwrap()).unwrap()
    }

    async fn connect(&self) -> Ws {
        let port = self.info()["port"].as_u64().unwrap();
        tokio_tungstenite::connect_async(format!("ws://127.0.0.1:{port}/bridge")).await.unwrap().0
    }

    async fn authed(&self, sessions: Value) -> Ws {
        let mut ws = self.connect().await;
        send(&mut ws, hello(self.info()["token"].as_str().unwrap(), BRIDGE_PROTOCOL_VERSION)).await;
        assert!(recv(&mut ws).await["result"]["flaskVersion"].is_string());
        // Flask asks for the sessions that already exist.
        let req = recv(&mut ws).await;
        assert_eq!(req["method"], "ide.listSessions");
        send(&mut ws, json!({"jsonrpc": "2.0", "id": req["id"], "result": {"sessions": sessions}})).await;
        ws
    }

    fn events(&self) -> Vec<BridgeEvent> {
        self.events.lock().unwrap().clone()
    }
}

fn hello(token: &str, version: i64) -> Value {
    json!({"jsonrpc": "2.0", "id": 1, "method": "bridge.hello", "params": {
        "token": token, "protocolVersion": version, "ide": {"name": "VS Code", "version": "1"}, "workspaceFolders": ["/w"]}})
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

/// True once the server closed the connection.
async fn is_closed(ws: &mut Ws, within: Duration) -> bool {
    matches!(
        tokio::time::timeout(within, async {
            loop {
                match ws.next().await {
                    None | Some(Err(_) | Ok(Message::Close(_))) => return,
                    _ => {}
                }
            }
        })
        .await,
        Ok(())
    )
}

fn s(id: &str) -> Value {
    json!({"sessionId": id, "name": id, "workspaceFolder": "/w"})
}

#[tokio::test]
async fn spec_0001_ca_01_and_02_discovery_file_exists_while_running_and_is_removed_on_exit() {
    let r = rig().await;
    let path = r.dir.join("bridge.json");
    let info = r.info();
    assert_eq!(info["protocolVersion"], BRIDGE_PROTOCOL_VERSION);
    assert!(info["port"].as_u64().unwrap() > 0 && info["token"].as_str().unwrap().len() >= 43);
    assert_eq!(info["pid"].as_u64(), Some(u64::from(std::process::id())));
    assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
    assert_eq!(std::fs::metadata(&r.dir).unwrap().permissions().mode() & 0o777, 0o700);
    r.svc.stop().await;
    assert!(!path.exists());
}

#[tokio::test]
async fn spec_0001_ca_03_wrong_token_gets_32001_and_is_closed() {
    let r = rig().await;
    let mut ws = r.connect().await;
    send(&mut ws, hello("nope", BRIDGE_PROTOCOL_VERSION)).await;
    assert_eq!(recv(&mut ws).await["error"]["code"], -32001);
    assert!(is_closed(&mut ws, Duration::from_secs(2)).await);
}

#[tokio::test]
async fn spec_0001_ca_04_silent_client_is_closed_after_five_seconds() {
    let r = rig().await;
    let mut ws = r.connect().await;
    assert!(!is_closed(&mut ws, Duration::from_secs(3)).await);
    assert!(is_closed(&mut ws, Duration::from_secs(4)).await);
}

#[tokio::test]
async fn spec_0001_ca_05_other_protocol_version_gets_32002_and_shows_the_issue() {
    let r = rig().await;
    let mut ws = r.connect().await;
    send(&mut ws, hello(r.info()["token"].as_str().unwrap(), BRIDGE_PROTOCOL_VERSION + 1)).await;
    assert_eq!(recv(&mut ws).await["error"]["code"], -32002);
    wait_until("issue", || async { r.svc.current().version_issue == BridgeVersionIssue::FlaskOutdated }).await;
    assert!(is_closed(&mut ws, Duration::from_secs(2)).await);
}

#[tokio::test]
async fn spec_0001_ca_06_origin_header_is_refused_with_403() {
    let r = rig().await;
    let port = r.info()["port"].as_u64().unwrap();
    let mut req = format!("ws://127.0.0.1:{port}/bridge").into_client_request().unwrap();
    req.headers_mut().insert("origin", "http://evil.test".parse().unwrap());
    match tokio_tungstenite::connect_async(req).await {
        Err(tokio_tungstenite::tungstenite::Error::Http(resp)) => assert_eq!(resp.status(), 403),
        other => panic!("expected HTTP 403, got {:?}", other.map(|_| ())),
    }
}

#[tokio::test]
async fn spec_0001_ca_07_session_started_then_uri_become_events_with_the_same_data() {
    let r = rig().await;
    let mut ws = r.authed(json!([])).await;
    send(&mut ws, json!({"jsonrpc": "2.0", "method": "session.started", "params": s("a")})).await;
    send(&mut ws, json!({"jsonrpc": "2.0", "method": "session.vmServiceAvailable", "params": {"sessionId": "a", "vmServiceUri": "ws://127.0.0.1:1/x=/ws"}})).await;
    wait_until("uri event", || async {
        r.events()
            .iter()
            .any(|e| matches!(e, BridgeEvent::VmServiceUriReceived { uri, .. } if uri == "ws://127.0.0.1:1/x=/ws"))
    })
    .await;
    let ev = r.events();
    let started = ev
        .iter()
        .position(|e| matches!(e, BridgeEvent::SessionStarted { session_id, .. } if session_id.0 == "a"))
        .unwrap();
    let uri = ev
        .iter()
        .position(|e| matches!(e, BridgeEvent::VmServiceUriReceived { session_id, .. } if session_id.0 == "a"))
        .unwrap();
    assert!(started < uri);
    // A different second URI is ignored (invariant).
    send(&mut ws, json!({"jsonrpc": "2.0", "method": "session.vmServiceAvailable", "params": {"sessionId": "a", "vmServiceUri": "ws://127.0.0.1:2/y=/ws"}})).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(r.events().iter().filter(|e| matches!(e, BridgeEvent::VmServiceUriReceived { .. })).count(), 1);
}

#[tokio::test]
async fn spec_0001_ca_08_dropped_link_ends_all_its_sessions() {
    let r = rig().await;
    let mut ws = r.authed(json!([])).await;
    for id in ["a", "b"] {
        send(&mut ws, json!({"jsonrpc": "2.0", "method": "session.started", "params": s(id)})).await;
    }
    wait_until("two sessions", || async {
        r.events().iter().filter(|e| matches!(e, BridgeEvent::SessionStarted { .. })).count() == 2
    })
    .await;
    assert!(r.svc.current().connected());
    drop(ws);
    wait_until("link lost", || async { r.events().iter().any(|e| matches!(e, BridgeEvent::LinkLost { .. })) }).await;
    assert_eq!(r.events().iter().filter(|e| matches!(e, BridgeEvent::SessionEnded { .. })).count(), 2);
    assert!(!r.svc.current().connected());
}

#[tokio::test]
async fn spec_0001_ca_09_sessions_already_running_are_listed_on_connect() {
    let r = rig().await;
    let _ws = r.authed(json!([{"sessionId": "old", "name": "old", "vmServiceUri": "ws://127.0.0.1:9/z=/ws"}])).await;
    wait_until("listed", || async {
        let ev = r.events();
        ev.iter().any(|e| matches!(e, BridgeEvent::SessionStarted { session_id, .. } if session_id.0 == "old"))
            && ev
                .iter()
                .any(|e| matches!(e, BridgeEvent::VmServiceUriReceived { session_id, .. } if session_id.0 == "old"))
    })
    .await;
}

#[tokio::test]
async fn spec_0001_ca_10_open_location_goes_only_to_the_window_that_owns_the_session() {
    let r = rig().await;
    let mut first = r.authed(json!([s("one")])).await;
    let mut second = r.authed(json!([s("two")])).await;
    wait_until("both", || async {
        r.events().iter().filter(|e| matches!(e, BridgeEvent::SessionStarted { .. })).count() == 2
    })
    .await;
    r.bus.publish(BridgeEvent::SourceLocationRequested {
        session_id: SessionId("two".into()),
        location: SourceLocation { uri: "package:a/b.dart".into(), line: 42, column: Some(7) },
    });
    let req = recv(&mut second).await;
    assert_eq!(req["method"], "ide.openLocation");
    assert_eq!(
        (req["params"]["uri"].as_str(), req["params"]["line"].as_u64(), req["params"]["column"].as_u64()),
        (Some("package:a/b.dart"), Some(42), Some(7))
    );
    assert!(
        tokio::time::timeout(Duration::from_millis(300), first.next()).await.is_err(),
        "first window must stay silent"
    );
}

#[tokio::test]
async fn spec_0001_malformed_json_and_batches_close_the_connection() {
    let r = rig().await;
    for bad in ["{oops", "[{\"a\":1}]"] {
        let mut ws = r.connect().await;
        ws.send(Message::text(bad)).await.unwrap();
        assert!(is_closed(&mut ws, Duration::from_secs(2)).await, "{bad}");
    }
}

// --- SPEC-0023: saúde dos vínculos ---

fn fast() -> BridgeTiming {
    BridgeTiming {
        heartbeat_every: Duration::from_millis(150),
        silence_limit: Duration::from_millis(450),
        ping_timeout: Duration::from_millis(150),
    }
}

/// Next `bridge.ping` from Flask, skipping anything else.
async fn next_ping(ws: &mut Ws) -> Value {
    loop {
        let m = recv(ws).await;
        if m["method"] == "bridge.ping" {
            return m;
        }
    }
}

async fn pong(ws: &mut Ws, ping: &Value) {
    send(ws, json!({"jsonrpc": "2.0", "id": ping["id"], "result": {"sentAt": ping["params"]["sentAt"]}})).await;
}

#[tokio::test]
async fn spec_0023_ca_01_flask_pings_and_the_pong_updates_latency_and_last_signal() {
    let r = rig_with(fast()).await;
    let mut ws = r.authed(json!([])).await;
    assert!(r.svc.current().links[0].latency_ms.is_none());
    let ping = next_ping(&mut ws).await;
    assert!(ping["params"]["sentAt"].is_i64());
    pong(&mut ws, &ping).await;
    wait_until("heartbeat", || async { r.svc.current().links[0].last_heartbeat_age.is_some() }).await;
    assert!(r.svc.current().links[0].latency_ms.is_some());
    assert!(r.events().iter().any(|e| matches!(e, BridgeEvent::LinkHeartbeatReceived { .. })));
}

#[tokio::test]
async fn spec_0023_ca_02_and_03_silent_link_turns_unresponsive_keeps_sessions_and_recovers_on_pong() {
    let r = rig_with(fast()).await;
    let mut ws = r.authed(json!([s("a")])).await;
    wait_until("session", || async { r.svc.current().links[0].session_ids.len() == 1 }).await;
    wait_until("unresponsive", || async { !r.svc.current().links[0].responsive }).await;
    assert!(r.events().iter().any(|e| matches!(e, BridgeEvent::LinkUnresponsive { .. })));
    assert!(!r.events().iter().any(|e| matches!(e, BridgeEvent::SessionEnded { .. })));
    assert_eq!(r.svc.current().links[0].session_ids.len(), 1);
    // Pings queued while silent are already lost; answer until a fresh one lands.
    tokio::time::timeout(Duration::from_secs(3), async {
        while !r.svc.current().links[0].responsive {
            let ping = next_ping(&mut ws).await;
            pong(&mut ws, &ping).await;
            tokio::time::sleep(Duration::from_millis(30)).await;
        }
    })
    .await
    .expect("connected again");
}

#[tokio::test]
async fn spec_0023_ca_05_test_connection_pings_every_link_now() {
    let r = rig().await; // 5 s timer: any ping within the test came from the button
    let mut a = r.authed(json!([])).await;
    let mut b = r.authed(json!([])).await;
    r.svc.test_connection();
    for ws in [&mut a, &mut b] {
        let ping = tokio::time::timeout(Duration::from_secs(1), next_ping(ws)).await.expect("ping now");
        pong(ws, &ping).await;
    }
    wait_until("both measured", || async { r.svc.current().links.iter().all(|l| l.latency_ms.is_some()) }).await;
}

#[tokio::test]
async fn spec_0023_ca_06_disconnect_closes_with_4000_and_closes_the_link() {
    let r = rig().await;
    let mut ws = r.authed(json!([s("a")])).await;
    wait_until("session", || async { r.svc.current().links.first().is_some_and(|l| l.session_ids.len() == 1) }).await;
    let id = r.svc.current().links[0].link_id.clone();
    r.svc.disconnect(&id).await;
    let code = tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            match ws.next().await {
                Some(Ok(Message::Close(Some(f)))) => return u16::from(f.code),
                Some(Ok(_)) => {}
                other => panic!("expected close frame, got {other:?}"),
            }
        }
    })
    .await
    .unwrap();
    assert_eq!(code, 4000);
    assert!(!r.svc.current().connected());
    assert!(r.events().iter().any(|e| matches!(e, BridgeEvent::LinkLost { .. })));
    assert_eq!(r.svc.current().recent_sessions.len(), 1);
}

/// This machine's non-loopback address, found without sending any packet.
fn lan_ip() -> Option<std::net::IpAddr> {
    let sock = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    sock.connect("192.0.2.1:9").ok()?; // TEST-NET-1: routing lookup only, UDP connect sends nothing
    sock.local_addr().ok().map(|a| a.ip()).filter(|ip| !ip.is_loopback() && !ip.is_unspecified())
}

#[tokio::test]
async fn spec_0023_ca_08_restart_rewrites_port_and_token_0600_on_loopback_only() {
    let r = rig().await;
    let before = r.info();
    r.svc.restart().await.unwrap();
    let after = r.info();
    assert_ne!(before["port"], after["port"]);
    assert_ne!(before["token"], after["token"]);
    let path = r.dir.join("bridge.json");
    assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
    let port = u16::try_from(after["port"].as_u64().unwrap()).unwrap();
    assert!(TcpStream::connect(("127.0.0.1", port)).await.is_ok());
    if let Some(ip) = lan_ip() {
        assert!(TcpStream::connect((ip, port)).await.is_err(), "must not listen on {ip}");
    }
    assert!(r.events().iter().any(|e| matches!(e, BridgeEvent::BridgeRestarted)));
}

#[tokio::test]
async fn spec_0023_ca_09_hello_without_extension_version_still_connects() {
    let r = rig().await;
    let _ws = r.authed(json!([])).await; // `hello()` sends no extensionVersion
    wait_until("linked", || async { r.svc.current().links.len() == 1 }).await;
    assert_eq!(r.svc.current().links[0].extension_version, None);
}

#[tokio::test]
async fn spec_0023_ca_11_session_comes_back_after_restart_with_the_same_uri() {
    let r = rig().await;
    let session = json!([{"sessionId": "a", "name": "a", "vmServiceUri": "ws://127.0.0.1:9/z=/ws"}]);
    let _old = r.authed(session.clone()).await;
    wait_until("uri", || async { r.events().iter().any(|e| matches!(e, BridgeEvent::VmServiceUriReceived { .. })) })
        .await;
    r.svc.restart().await.unwrap();
    wait_until("ended", || async { r.events().iter().any(|e| matches!(e, BridgeEvent::SessionEnded { .. })) }).await;
    let _new = r.authed(session).await; // the extension reconnects through the rewritten file
    wait_until("back", || async {
        r.events()
            .iter()
            .filter(|e| {
                matches!(e, BridgeEvent::VmServiceUriReceived { session_id, uri }
                if session_id.0 == "a" && uri == "ws://127.0.0.1:9/z=/ws")
            })
            .count()
            == 2
    })
    .await;
}

#[tokio::test]
async fn spec_0026_ca_01_session_started_carries_the_device_name() {
    let r = rig().await;
    let mut ws = r.authed(json!([])).await;
    let params = json!({"sessionId": "a", "name": "a", "deviceName": "Pixel 8"});
    send(&mut ws, json!({"jsonrpc": "2.0", "method": "session.started", "params": params})).await;
    wait_until("device", || async {
        r.events()
            .iter()
            .any(|e| matches!(e, BridgeEvent::SessionStarted { device_name: Some(d), .. } if d == "Pixel 8"))
    })
    .await;
}
