//! SPEC-0017: call stack de isolates pausados, ponta a ponta contra um VM Service falso.
mod support;

use flask::contexts::bridge::public::BridgeEvent;
use flask::contexts::call_stack::application::CallStackService;
use flask::contexts::call_stack::domain::{CallStackEvent, FrameKind};
use flask::contexts::call_stack::infrastructure::VmCallStackGateway;
use flask::contexts::session::application::{SessionService, SessionStatus, VmChannels};
use flask::contexts::session::infrastructure::{FORBIDDEN_VM_SERVICE_METHODS, VmServiceGatewayImpl};
use flask::shared_kernel::{EventBus, SessionId, Subscription, as_event};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use support::{FakeVm, isolate, wait_until};

/// What the fake VM answers; tests change it before the pause.
struct Script {
    paused_at_connect: bool,
    stack: Result<Value, (i64, String)>,
}

fn stack() -> Value {
    let loc = |line: Value| json!({"script": {"type": "@Script", "id": "scripts/1", "uri": "package:sample_app/main.dart"}, "tokenPos": 120, "line": line, "column": 7});
    json!({"type": "Stack", "truncated": false,
    "frames": [{"kind": "Regular", "code": {"name": "sync"}, "location": loc(json!(42))}],
    "asyncCausalFrames": [
        {"kind": "AsyncCausal", "code": {"name": "_increment"}, "location": loc(json!(42)),
         "vars": [{"type": "BoundVariable", "name": "items", "value": {"type": "@Instance", "kind": "List", "id": "objects/list", "class": {"name": "_GrowableList"}, "length": 250}}]},
        {"kind": "AsyncSuspensionMarker"},
        {"kind": "AsyncCausal", "code": {"name": "build"}, "location": loc(Value::Null)},
        {"kind": "AsyncCausal", "code": {"name": "main"}, "location": loc(Value::Null)}
    ]})
}

struct Rig {
    vm: FakeVm,
    svc: Arc<CallStackService>,
    id: SessionId,
    sub: Subscription,
}

async fn rig(script: Script) -> Rig {
    let (vm, bus) = (FakeVm::start().await, EventBus::default());
    let script = Arc::new(Mutex::new(script));
    let s = script.clone();
    vm.set_custom(move |m, p| {
        let s = s.lock().unwrap();
        match m {
            "getVM" => Some(Ok(json!({"type": "VM", "isolates": [isolate("isolates/1", "main")], "systemIsolates": []}))),
            "getIsolate" => {
                let pause = if s.paused_at_connect {
                    json!({"type": "Event", "kind": "PauseBreakpoint", "isolate": isolate("isolates/1", "main")})
                } else {
                    json!({"type": "Event", "kind": "Resume"})
                };
                Some(Ok(json!({"type": "Isolate", "id": "isolates/1", "name": "main", "runnable": true,
                    "extensionRPCs": ["ext.flutter.debugPaint"], "pauseEvent": pause,
                    "rootLib": {"id": "libraries/1", "uri": "package:sample_app/main.dart"}})))
            }
            "getStack" => Some(s.stack.clone()),
            "getObject" if p["objectId"] == "scripts/1" => {
                Some(Ok(json!({"type": "Script", "id": "scripts/1", "tokenPosTable": [[42, 120, 7]]})))
            }
            "getObject" => Some(Ok(json!({"type": "Instance", "kind": "List", "length": 250,
                "elements": (0..100).map(|i| json!({"type": "@Instance", "kind": "Int", "valueAsString": i.to_string()})).collect::<Vec<_>>()}))),
            _ => None,
        }
    });
    let sessions = SessionService::new(Arc::new(VmServiceGatewayImpl::default()), bus.clone(), Duration::from_secs(5));
    let channels: Arc<dyn VmChannels> = sessions.clone();
    let svc = CallStackService::new(Arc::new(VmCallStackGateway::new(channels)), bus.clone());
    sessions.start();
    svc.start();
    let sub = bus.subscribe();
    let id = SessionId("a".into());
    bus.publish(BridgeEvent::SessionStarted {
        session_id: id.clone(),
        name: "a".into(),
        workspace_folder: None,
        device_name: None,
    });
    bus.publish(BridgeEvent::VmServiceUriReceived { session_id: id.clone(), uri: vm.uri.clone() });
    wait_until("connected", || async {
        sessions.current().sessions.first().is_some_and(|s| s.status == SessionStatus::Connected)
    })
    .await;
    wait_until("listening to Debug", || async { vm.calls_of("streamListen").iter().any(|p| p["streamId"] == "Debug") })
        .await;
    Rig { vm, svc, id, sub }
}

fn pause(vm: &FakeVm) {
    vm.push_event(
        "Debug",
        json!({"type": "Event", "kind": "PauseBreakpoint", "isolate": isolate("isolates/1", "main")}),
    );
}

fn running() -> Script {
    Script { paused_at_connect: false, stack: Ok(stack()) }
}

async fn loaded(r: &Rig) {
    wait_until("stack loaded", || async { r.svc.view(&r.id).paused.first().is_some_and(|p| p.stack.is_some()) }).await;
}

async fn events_until_loaded(sub: &mut Subscription) -> Vec<CallStackEvent> {
    let mut seen = vec![];
    while let Ok(Some(e)) = tokio::time::timeout(Duration::from_secs(3), sub.next()).await {
        if let Some(e) = as_event::<CallStackEvent>(&e) {
            seen.push(e.clone());
            if matches!(e, CallStackEvent::CallStackLoaded { .. }) {
                break;
            }
        }
    }
    seen
}

#[tokio::test]
async fn spec_0017_ca_01_pause_breakpoint_asks_for_the_stack_once_and_emits_call_stack_loaded() {
    let mut r = rig(running()).await;
    pause(&r.vm);
    pause(&r.vm); // a repeated pause event is the same pause
    let events = events_until_loaded(&mut r.sub).await;
    assert!(matches!(events.last(), Some(CallStackEvent::CallStackLoaded { frames: 4, .. })), "{events:?}");
    tokio::time::sleep(Duration::from_millis(100)).await;
    let calls = r.vm.calls_of("getStack");
    assert_eq!(calls.len(), 1);
    assert_eq!((&calls[0]["isolateId"], &calls[0]["limit"]), (&json!("isolates/1"), &json!(200)));
}

#[tokio::test]
async fn spec_0017_ca_02_async_causal_frames_are_shown() {
    let r = rig(running()).await;
    pause(&r.vm);
    loaded(&r).await;
    let frames = r.svc.view(&r.id).paused[0].stack.clone().unwrap().frames;
    let kinds: Vec<_> = frames.iter().map(|f| f.kind).collect();
    assert_eq!(
        kinds,
        [FrameKind::AsyncCausal, FrameKind::AsyncSuspensionMarker, FrameKind::AsyncCausal, FrameKind::AsyncCausal]
    );
    assert_eq!(r.svc.view(&r.id).selected, Some(("isolates/1".into(), 0)));
}

#[tokio::test]
async fn spec_0017_ca_05_get_stack_error_106_removes_the_isolate_without_error() {
    let r = rig(Script { paused_at_connect: false, stack: Err((106, "Isolate must be paused".into())) }).await;
    pause(&r.vm);
    wait_until("getStack called", || async { !r.vm.calls_of("getStack").is_empty() }).await;
    wait_until("removed", || async { r.svc.view(&r.id).paused.is_empty() }).await;
}

#[tokio::test]
async fn spec_0017_ca_06_missing_lines_come_from_the_script_fetched_once() {
    let r = rig(running()).await;
    pause(&r.vm);
    loaded(&r).await;
    let frames = r.svc.view(&r.id).paused[0].stack.clone().unwrap().frames;
    assert_eq!(frames[2].location.as_ref().map(|l| (l.line, l.column)), Some((42, Some(7))));
    assert_eq!(frames[3].location.as_ref().map(|l| l.line), Some(42));
    let script_reads = r.vm.calls_of("getObject").into_iter().filter(|p| p["objectId"] == "scripts/1").count();
    assert_eq!(script_reads, 1);
}

#[tokio::test]
async fn spec_0017_ca_07_first_expansion_of_a_list_asks_for_offset_0_count_100() {
    let r = rig(running()).await;
    pause(&r.vm);
    loaded(&r).await;
    r.svc.expand(&r.id, "isolates/1", "objects/list");
    wait_until("page loaded", || async {
        r.svc.expansion(&r.id, "isolates/1", "objects/list").is_some_and(|e| e.page.children.len() == 100)
    })
    .await;
    let call = r.vm.calls_of("getObject").into_iter().find(|p| p["objectId"] == "objects/list").unwrap();
    assert_eq!((&call["offset"], &call["count"]), (&json!(0), &json!(100)));
    assert_eq!(r.svc.expansion(&r.id, "isolates/1", "objects/list").unwrap().page.total, Some(250));
    r.svc.load_more(&r.id, "isolates/1", "objects/list");
    wait_until("second page", || async {
        r.vm.calls_of("getObject").iter().any(|p| p["objectId"] == "objects/list" && p["offset"] == 100)
    })
    .await;
}

#[tokio::test]
async fn spec_0017_ca_08_an_isolate_paused_at_connect_has_its_stack_loaded() {
    let r = rig(Script { paused_at_connect: true, stack: Ok(stack()) }).await;
    loaded(&r).await;
    assert_eq!(r.vm.calls_of("getStack").len(), 1);
}

#[tokio::test]
async fn spec_0017_ca_10_pause_view_expand_resume_calls_no_forbidden_method() {
    let r = rig(running()).await;
    pause(&r.vm);
    loaded(&r).await;
    r.svc.expand(&r.id, "isolates/1", "objects/list");
    wait_until("expanded", || async {
        r.svc.expansion(&r.id, "isolates/1", "objects/list").is_some_and(|e| !e.loading)
    })
    .await;
    r.vm.push_event("Debug", json!({"type": "Event", "kind": "Resume", "isolate": isolate("isolates/1", "main")}));
    wait_until("resumed", || async { r.svc.view(&r.id).paused.is_empty() }).await;
    let methods = r.vm.methods();
    assert!(methods.iter().all(|m| !FORBIDDEN_VM_SERVICE_METHODS.contains(&m.as_str())), "{methods:?}");
}

#[tokio::test]
async fn spec_0017_ca_11_opening_a_frame_requests_its_source_location() {
    let mut r = rig(running()).await;
    pause(&r.vm);
    loaded(&r).await;
    let frame = r.svc.view(&r.id).paused[0].stack.clone().unwrap().frames[0].clone();
    r.svc.open_in_editor(&r.id, frame.location.unwrap());
    let mut found = None;
    while let Ok(Some(e)) = tokio::time::timeout(Duration::from_secs(3), r.sub.next()).await {
        if let Some(BridgeEvent::SourceLocationRequested { location, .. }) = as_event::<BridgeEvent>(&e) {
            found = Some(location.clone());
            break;
        }
    }
    let l = found.expect("SourceLocationRequested");
    assert_eq!((l.uri.as_str(), l.line, l.column), ("package:sample_app/main.dart", 42, Some(7)));
}
