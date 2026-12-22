//! SPEC-0012: auditoria de acessibilidade, ponta a ponta contra um VM Service falso.
mod support;

use async_trait::async_trait;
use flask::contexts::accessibility::application::{AccessibilityGateway, AccessibilityService};
use flask::contexts::accessibility::domain::A11yRule;
use flask::contexts::accessibility::infrastructure::{
    DUMP_EXTENSION, ENSURE_SEMANTICS, SEMANTICS_LIBRARY, VmAccessibilityGateway,
};
use flask::contexts::bridge::public::BridgeEvent;
use flask::contexts::session::application::{SessionService, SessionStatus, VmChannels};
use flask::contexts::session::infrastructure::VmServiceGatewayImpl;
use flask::contexts::session::public::{BuildMode, SessionEvent};
use flask::shared_kernel::{EventBus, IsolateRef, SessionId, SystemClock};
use serde_json::json;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use support::{FakeVm, isolate, wait_until};

const DUMP: &str = "SemanticsNode#0\n │ Rect.fromLTRB(0.0, 0.0, 400.0, 800.0)\n │\n └─SemanticsNode#7\n     Rect.fromLTRB(0.0, 0.0, 48.0, 48.0)\n     actions: focus, tap\n     flags: isButton, hasEnabledState, isEnabled, isFocusable\n";

struct Rig {
    vm: FakeVm,
    svc: Arc<AccessibilityService>,
    id: SessionId,
}

async fn rig(debug: bool) -> Rig {
    let (vm, bus) = (FakeVm::start().await, EventBus::default());
    let rpcs = if debug { json!(["ext.flutter.debugPaint", DUMP_EXTENSION]) } else { json!([]) };
    vm.set_custom(move |m, _p| match m {
        "getVM" => Some(Ok(json!({"type": "VM", "operatingSystem": "android",
            "isolates": [isolate("isolates/1", "main")], "systemIsolates": []}))),
        "getIsolate" => Some(Ok(json!({"type": "Isolate", "runnable": true, "extensionRPCs": rpcs,
            "rootLib": {"id": "libraries/1"},
            "libraries": [{"type": "@Library", "id": "libraries/1", "uri": "package:sample_app/main.dart"},
                          {"type": "@Library", "id": "libraries/42", "uri": SEMANTICS_LIBRARY}]}))),
        "evaluate" => Some(Ok(json!({"type": "@Instance", "kind": "PlainInstance", "id": "objects/handle"}))),
        "invoke" => Some(Ok(json!({"type": "@Instance", "kind": "Null"}))),
        m if m == DUMP_EXTENSION => Some(Ok(json!({"type": "_extensionType", "method": m, "data": DUMP}))),
        _ => None,
    });
    let sessions = SessionService::new(Arc::new(VmServiceGatewayImpl::default()), bus.clone(), Duration::from_secs(5));
    let channels: Arc<dyn VmChannels> = sessions.clone();
    let svc =
        AccessibilityService::new(Arc::new(VmAccessibilityGateway::new(channels)), Arc::new(SystemClock), bus.clone());
    sessions.start();
    svc.start();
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
    wait_until("audit entry", || async { svc.view(&id).connected }).await;
    Rig { vm, svc, id }
}

fn index_of(vm: &FakeVm, method: &str) -> Option<usize> {
    vm.methods().iter().position(|m| m == method)
}

#[tokio::test]
async fn spec_0012_ca_07_enable_and_analyze_evaluates_ensure_semantics_on_the_binding_library_then_dumps() {
    let r = rig(true).await;
    r.svc.enable_and_analyze(&r.id).await;
    let eval = &r.vm.calls_of("evaluate")[0];
    assert_eq!(
        (&eval["targetId"], &eval["expression"], &eval["disableBreakpoints"]),
        (&json!("libraries/42"), &json!(ENSURE_SEMANTICS), &json!(true))
    );
    assert!(index_of(&r.vm, "evaluate").unwrap() < index_of(&r.vm, DUMP_EXTENSION).expect("dump called"));
    let view = r.svc.view(&r.id);
    assert!(view.semantics_enabled && view.failure.is_none());
    assert_eq!(view.tree.unwrap().count(), 2);
}

#[tokio::test]
async fn spec_0012_ca_09_a_button_without_label_is_listed_as_missing_label() {
    // The sample_app's unlabeled icon button, as the framework dumps it; on the device it is checked by hand.
    let r = rig(true).await;
    r.svc.enable_and_analyze(&r.id).await;
    let view = r.svc.view(&r.id);
    assert_eq!(view.issues.iter().map(|i| (i.rule, i.node_id)).collect::<Vec<_>>(), [(A11yRule::MissingLabel, 7)]);
    assert_eq!(view.min_tap_target, 48.0);
}

#[tokio::test]
async fn spec_0012_ca_08_turning_semantics_off_disposes_the_handle_once() {
    let r = rig(true).await;
    r.svc.enable_and_analyze(&r.id).await;
    r.svc.release(&r.id).await;
    r.svc.release(&r.id).await;
    let invokes = r.vm.calls_of("invoke");
    assert_eq!(invokes.len(), 1);
    assert_eq!((&invokes[0]["targetId"], &invokes[0]["selector"]), (&json!("objects/handle"), &json!("dispose")));
    assert!(!r.svc.view(&r.id).semantics_enabled);
}

#[tokio::test]
async fn spec_0012_ca_10_profile_sessions_call_neither_evaluate_nor_the_dump() {
    let r = rig(false).await;
    r.svc.enable_and_analyze(&r.id).await;
    r.svc.analyze(&r.id).await;
    assert!(index_of(&r.vm, "evaluate").is_none() && index_of(&r.vm, DUMP_EXTENSION).is_none());
    assert!(!r.svc.view(&r.id).debug);
}

/// Records the calls; the VM connection is already gone when `Disconnected` arrives.
#[derive(Default)]
struct Recording(Mutex<Vec<String>>);

#[async_trait]
impl AccessibilityGateway for Recording {
    async fn operating_system(&self, _: &SessionId) -> Result<String, String> {
        Ok("ios".into())
    }
    async fn ensure_semantics(&self, _: &SessionId, _: &str) -> Result<String, String> {
        Ok("objects/h".into())
    }
    async fn dispose_semantics(&self, _: &SessionId, _: &str, handle: &str) -> Result<(), String> {
        self.0.lock().unwrap().push(handle.into());
        Err("conexão encerrada".into())
    }
    async fn dump_semantics(&self, _: &SessionId, _: &str) -> Result<String, String> {
        Ok(String::new())
    }
}

#[tokio::test]
async fn spec_0012_ca_08_disconnect_disposes_the_handle_once() {
    let (bus, gateway) = (EventBus::default(), Arc::new(Recording::default()));
    let svc = AccessibilityService::new(gateway.clone(), Arc::new(SystemClock), bus.clone());
    svc.start();
    let id = SessionId("a".into());
    let main = IsolateRef { id: "isolates/1".into(), name: "main".into() };
    bus.publish(SessionEvent::Connected { session_id: id.clone(), build_mode: BuildMode::Debug, main_isolate: main });
    wait_until("entry", || async { svc.view(&id).connected }).await;
    svc.enable_and_analyze(&id).await;
    bus.publish(SessionEvent::Disconnected { session_id: id.clone() });
    bus.publish(SessionEvent::Disconnected { session_id: id.clone() });
    wait_until("released", || async { !svc.view(&id).semantics_enabled }).await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(*gateway.0.lock().unwrap(), ["objects/h"]);
}
