//! SPEC-0002: anexação à sessão de debug, contra um VM Service falso.
mod support;

use flask::contexts::bridge::public::BridgeEvent;
use flask::contexts::session::application::{SessionService, SessionStatus, VmChannels};
use flask::contexts::session::infrastructure::VmServiceGatewayImpl;
use flask::contexts::session::public::{BuildMode, SessionEvent};
use flask::shared_kernel::{EventBus, SessionId, Subscription};
use serde_json::json;
use std::sync::Arc;
use std::time::Duration;
use support::{FakeVm, isolate, wait_until};

fn sid(s: &str) -> SessionId {
    SessionId(s.into())
}

type Observer = Arc<dyn Fn(&str) + Send + Sync>;

struct Rig {
    bus: EventBus,
    svc: Arc<SessionService>,
    log: Subscription,
    seen: Vec<SessionEvent>,
}

fn rig(timeout: Duration, observer: Option<Observer>) -> Rig {
    let bus = EventBus::default();
    let log = bus.subscribe();
    let svc = SessionService::new(Arc::new(VmServiceGatewayImpl { on_method: observer }), bus.clone(), timeout);
    svc.start();
    Rig { bus, svc, log, seen: vec![] }
}

impl Rig {
    fn ide_session(&self, id: &str, uri: Option<&str>) {
        self.bus.publish(BridgeEvent::SessionStarted {
            session_id: sid(id),
            name: id.into(),
            workspace_folder: None,
            device_name: None,
        });
        if let Some(u) = uri {
            self.bus.publish(BridgeEvent::VmServiceUriReceived { session_id: sid(id), uri: u.into() });
        }
    }

    async fn status(&self, id: &str) -> Option<SessionStatus> {
        self.svc.current().sessions.iter().find(|s| s.id == sid(id)).map(|s| s.status)
    }

    async fn wait_status(&self, id: &str, want: SessionStatus) {
        wait_until(&format!("{id} -> {want:?}"), || async { self.status(id).await == Some(want) }).await;
    }

    /// Session events seen so far.
    fn drain(&mut self) -> Vec<SessionEvent> {
        while let Some(Some(e)) = self.log.next().now_or_never() {
            if let Some(s) = e.downcast_ref::<SessionEvent>() {
                self.seen.push(s.clone());
            }
        }
        self.seen.clone()
    }

    async fn wait_event(&mut self, what: &str, f: fn(&SessionEvent) -> bool) {
        for _ in 0..300 {
            if self.drain().iter().any(f) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("timeout waiting for: {what}");
    }
}

use futures_util::FutureExt;

#[tokio::test]
async fn spec_0002_ca_01_non_local_host_fails_the_session() {
    let r = rig(Duration::from_secs(5), None);
    r.ide_session("a", Some("http://192.168.0.10:5000/x=/"));
    r.wait_status("a", SessionStatus::Failed).await;
    let s = &r.svc.current().sessions[0];
    assert_eq!(s.failure_reason.as_deref(), Some("host não local"));
}

#[tokio::test]
async fn spec_0002_ca_03_connects_in_debug_with_main_isolate() {
    let vm = FakeVm::start().await;
    let r = rig(Duration::from_secs(5), None);
    r.ide_session("a", Some(&vm.uri));
    r.wait_status("a", SessionStatus::Connected).await;
    let s = &r.svc.current().sessions[0];
    assert_eq!(s.build_mode, Some(BuildMode::Debug));
    assert_eq!(s.main_isolate.as_ref().unwrap().name, "main");
    assert_eq!(s.protocol_version.as_deref(), Some("4.0"));
    assert_eq!(r.svc.current().active_id, Some(sid("a")));
}

#[tokio::test]
async fn spec_0002_ca_04_connects_in_profile_without_debug_extensions() {
    let vm = FakeVm::start().await;
    vm.state.lock().unwrap().extension_rpcs.clear();
    let r = rig(Duration::from_secs(5), None);
    r.ide_session("a", Some(&vm.uri));
    r.wait_status("a", SessionStatus::Connected).await;
    assert_eq!(r.svc.current().sessions[0].build_mode, Some(BuildMode::Profile));
}

#[tokio::test]
async fn spec_0002_ca_05_handshake_timeout_fails_the_session() {
    // Accepts the TCP connection and never completes the WebSocket handshake.
    let silent = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = silent.local_addr().unwrap().port();
    tokio::spawn(async move {
        let mut held = vec![];
        while let Ok(c) = silent.accept().await {
            held.push(c);
        }
    });
    let r = rig(Duration::from_millis(300), None);
    r.ide_session("a", Some(&format!("http://127.0.0.1:{port}/x=/")));
    r.wait_status("a", SessionStatus::Failed).await;
    assert!(r.svc.current().sessions[0].failure_reason.as_deref().unwrap().starts_with("tempo esgotado"));
}

#[tokio::test]
async fn spec_0002_ca_06_hot_restart_swaps_the_main_isolate_without_disconnecting() {
    let vm = FakeVm::start().await;
    let mut r = rig(Duration::from_secs(5), None);
    r.ide_session("a", Some(&vm.uri));
    r.wait_status("a", SessionStatus::Connected).await;
    vm.push_event("Isolate", json!({"kind": "IsolateExit", "isolate": isolate("isolates/1", "main")}));
    vm.push_event("Isolate", json!({"kind": "IsolateStart", "isolate": isolate("isolates/2", "main")}));
    r.wait_event("MainIsolateChanged", |e| matches!(e, SessionEvent::MainIsolateChanged { .. })).await;
    let events = r.drain();
    let pos = |f: fn(&SessionEvent) -> bool| events.iter().position(f).expect("event");
    assert!(
        pos(|e| matches!(e, SessionEvent::IsolateExited { .. }))
            < pos(|e| matches!(e, SessionEvent::IsolateStarted { .. }))
    );
    assert!(events.iter().any(|e| matches!(e, SessionEvent::MainIsolateChanged { .. })));
    assert!(!events.iter().any(|e| matches!(e, SessionEvent::Disconnected { .. })));
}

#[tokio::test]
async fn spec_0002_ca_07_hot_reload_emits_isolate_reloaded() {
    let vm = FakeVm::start().await;
    let mut r = rig(Duration::from_secs(5), None);
    r.ide_session("a", Some(&vm.uri));
    r.wait_status("a", SessionStatus::Connected).await;
    vm.push_event("Isolate", json!({"kind": "IsolateReload", "isolateGroup": {"id": "g1"}}));
    wait_until("reload", || async { vm.methods().iter().filter(|m| *m == "getVM").count() >= 2 }).await;
    r.wait_event("IsolateReloaded", |e| matches!(e, SessionEvent::IsolateReloaded { .. })).await;
}

#[tokio::test]
async fn spec_0002_ca_08_ide_ending_the_session_disconnects_and_closes_the_socket() {
    let vm = FakeVm::start().await;
    let r = rig(Duration::from_secs(5), None);
    r.ide_session("a", Some(&vm.uri));
    r.wait_status("a", SessionStatus::Connected).await;
    let channel = r.svc.channel_of(&sid("a")).expect("channel while connected");
    r.bus.publish(BridgeEvent::SessionEnded { session_id: sid("a") });
    r.wait_status("a", SessionStatus::Disconnected).await;
    assert!(r.svc.channel_of(&sid("a")).is_none());
    wait_until("socket closed", || async { channel.call("getVM", Default::default()).await.is_err() }).await;
}

#[tokio::test]
async fn spec_0002_ca_08_remote_socket_drop_disconnects() {
    let vm = FakeVm::start().await;
    let r = rig(Duration::from_secs(5), None);
    r.ide_session("a", Some(&vm.uri));
    r.wait_status("a", SessionStatus::Connected).await;
    vm.close_connections();
    r.wait_status("a", SessionStatus::Disconnected).await;
}

#[tokio::test]
async fn spec_0002_ca_09_other_session_becomes_active_when_the_active_one_disconnects() {
    let (vm1, vm2) = (FakeVm::start().await, FakeVm::start().await);
    let r = rig(Duration::from_secs(5), None);
    r.ide_session("a", Some(&vm1.uri));
    r.wait_status("a", SessionStatus::Connected).await;
    r.ide_session("b", Some(&vm2.uri));
    r.wait_status("b", SessionStatus::Connected).await;
    assert_eq!(r.svc.current().active_id, Some(sid("a")));
    r.bus.publish(BridgeEvent::SessionEnded { session_id: sid("a") });
    r.wait_status("a", SessionStatus::Disconnected).await;
    assert_eq!(r.svc.current().active_id, Some(sid("b")));
}

#[tokio::test]
async fn spec_0002_ca_10_no_forbidden_method_in_a_full_cycle() {
    let vm = FakeVm::start().await;
    let seen = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let s2 = seen.clone();
    let r = rig(Duration::from_secs(5), Some(Arc::new(move |m| s2.lock().unwrap().push(m.to_string()))));
    r.ide_session("a", Some(&vm.uri));
    r.wait_status("a", SessionStatus::Connected).await;
    vm.push_event("Isolate", json!({"kind": "IsolateReload", "isolate": isolate("isolates/1", "main")}));
    vm.push_event("Isolate", json!({"kind": "IsolateExit", "isolate": isolate("isolates/1", "main")}));
    vm.push_event("Isolate", json!({"kind": "IsolateStart", "isolate": isolate("isolates/2", "main")}));
    wait_until("restart", || async {
        r.svc.current().sessions[0].main_isolate.as_ref().is_some_and(|m| m.id == "isolates/2")
    })
    .await;
    r.bus.publish(BridgeEvent::SessionEnded { session_id: sid("a") });
    r.wait_status("a", SessionStatus::Disconnected).await;
    use flask::contexts::session::infrastructure::FORBIDDEN_VM_SERVICE_METHODS as FORBIDDEN;
    for m in vm.methods().iter().chain(seen.lock().unwrap().iter()) {
        assert!(!FORBIDDEN.contains(&m.as_str()), "forbidden method sent: {m}");
    }
    assert!(!seen.lock().unwrap().is_empty());
}

#[tokio::test]
async fn spec_0002_ca_12_only_the_ten_most_recent_disconnected_sessions_stay() {
    let r = rig(Duration::from_secs(5), None);
    for i in 0..11 {
        let id = format!("s{i}");
        r.ide_session(&id, None);
        wait_until("listed", || async { r.status(&id).await.is_some() }).await;
        r.bus.publish(BridgeEvent::SessionEnded { session_id: sid(&id) });
        r.wait_status(&id, SessionStatus::Disconnected).await;
    }
    let names: Vec<_> = r.svc.current().sessions.iter().map(|s| s.name.clone()).collect();
    assert_eq!(names.len(), 10);
    assert_eq!(names.first().map(String::as_str), Some("s1"));
}

// --- SPEC-0026: dispositivo e versões da sessão ---

fn target(r: &Rig) -> flask::contexts::session::domain::SessionTarget {
    r.svc.current().sessions[0].target.clone()
}

/// The VM answers getVM with a platform and version, and the flutterVersion service method.
fn vm_with_versions(vm: &FakeVm) {
    vm.set_custom(|method, _| match method {
        "getVM" => Some(Ok(json!({"type": "VM", "isolates": [isolate("isolates/1", "main")], "systemIsolates": [],
            "operatingSystem": "android", "version": "3.5.0 (stable) (Tue Jul 30 15:34:06 2024 +0000) on \"android_arm64\""}))),
        "s0.flutterVersion" => Some(Ok(json!({"type": "Success", "frameworkVersion": "3.24.0"}))),
        _ => None,
    });
}

#[tokio::test]
async fn spec_0026_ca_01_device_name_from_the_ide_reaches_the_session() {
    let r = rig(Duration::from_secs(5), None);
    r.bus.publish(BridgeEvent::SessionStarted {
        session_id: sid("a"),
        name: "a".into(),
        workspace_folder: None,
        device_name: Some("Pixel 8".into()),
    });
    wait_until("device", || async { r.svc.current().sessions.first().is_some_and(|s| s.target.device_name.is_some()) })
        .await;
    assert_eq!(target(&r).device_name.as_deref(), Some("Pixel 8"));
}

#[tokio::test]
async fn spec_0026_ca_03_dart_version_and_platform_come_from_get_vm() {
    let vm = FakeVm::start().await;
    vm_with_versions(&vm);
    let r = rig(Duration::from_secs(5), None);
    r.ide_session("a", Some(&vm.uri));
    r.wait_status("a", SessionStatus::Connected).await;
    let t = target(&r);
    assert_eq!((t.dart_version.as_deref(), t.operating_system.as_deref()), (Some("3.5.0"), Some("android")));
}

#[tokio::test]
async fn spec_0026_ca_04_and_06_flutter_version_is_read_after_connected_when_the_service_registers() {
    let vm = FakeVm::start().await;
    vm_with_versions(&vm);
    let connected_first = Arc::new(std::sync::Mutex::new(None::<bool>));
    let svc_cell = Arc::new(std::sync::OnceLock::<Arc<SessionService>>::new());
    let (flag, cell) = (connected_first.clone(), svc_cell.clone());
    let observer: Observer = Arc::new(move |m| {
        if m == "s0.flutterVersion" {
            let connected = cell.get().is_some_and(|s| s.current().sessions[0].status == SessionStatus::Connected);
            flag.lock().unwrap().get_or_insert(connected);
        }
    });
    let r = rig(Duration::from_secs(5), Some(observer));
    let _ = svc_cell.set(r.svc.clone());
    r.ide_session("a", Some(&vm.uri));
    r.wait_status("a", SessionStatus::Connected).await;
    wait_until("listening to Service", || async {
        vm.calls_of("streamListen").iter().any(|p| p["streamId"] == "Service")
    })
    .await;
    assert!(target(&r).flutter_version.is_none());
    vm.push_event(
        "Service",
        json!({"kind": "ServiceRegistered", "service": "flutterVersion", "method": "s0.flutterVersion"}),
    );
    wait_until("flutter version", || async { target(&r).flutter_version.is_some() }).await;
    assert_eq!(target(&r).flutter_version.as_deref(), Some("3.24.0"));
    assert_eq!(*connected_first.lock().unwrap(), Some(true), "Connected before any flutterVersion call");
}

#[tokio::test]
async fn spec_0026_ca_05_without_the_service_flutter_stays_absent_silently() {
    let vm = FakeVm::start().await;
    vm_with_versions(&vm);
    let r = rig(Duration::from_secs(5), None);
    r.ide_session("a", Some(&vm.uri));
    r.wait_status("a", SessionStatus::Connected).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    let s = &r.svc.current().sessions[0];
    assert_eq!(
        (s.target.flutter_version.as_ref(), s.failure_reason.as_ref(), s.status),
        (None, None, SessionStatus::Connected)
    );
    assert!(!vm.methods().iter().any(|m| m.contains("flutterVersion")));
}
