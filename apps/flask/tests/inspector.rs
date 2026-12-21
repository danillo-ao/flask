//! SPEC-0009: Flutter inspector, ponta a ponta contra um VM Service falso.
mod support;

use flask::contexts::bridge::public::BridgeEvent;
use flask::contexts::inspector::application::{Fetch, InspectorService};
use flask::contexts::inspector::infrastructure::VmInspectorGateway;
use flask::contexts::inspector::public::InspectorEvent;
use flask::contexts::session::application::{SessionService, SessionStatus, VmChannels};
use flask::contexts::session::infrastructure::VmServiceGatewayImpl;
use flask::shared_kernel::{EventBus, SessionId, as_event};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use support::{FakeVm, isolate, wait_until};

struct Rig {
    vm: FakeVm,
    insp: Arc<InspectorService>,
    events: Arc<Mutex<Vec<InspectorEvent>>>,
    bridge: Arc<Mutex<Vec<BridgeEvent>>>,
    id: SessionId,
}

fn tree() -> Value {
    json!({"valueId": "inspector-1", "description": "MaterialApp", "widgetRuntimeType": "MaterialApp",
        "createdByLocalProject": true, "hasChildren": true,
        "creationLocation": {"file": "file:///p/lib/main.dart", "line": 12, "column": 5},
        "children": [{"valueId": "inspector-2", "description": "Scaffold", "widgetRuntimeType": "Scaffold",
            "createdByLocalProject": true, "hasChildren": false, "children": []}]})
}

/// A chain of `depth` nodes: a full tree nests far deeper than the summary.
fn deep_tree(depth: usize) -> Value {
    (0..depth).rev().fold(Value::Null, |child, i| {
        let children = if child.is_null() { json!([]) } else { json!([child]) };
        json!({"valueId": format!("n{i}"), "description": "Padding", "widgetRuntimeType": "Padding", "children": children})
    })
}

/// `new_tree_api`: whether `getRootWidgetTree` is registered. `debug`: whether the session is a debug build.
async fn rig(new_tree_api: bool, debug: bool) -> Rig {
    let (vm, bus) = (FakeVm::start().await, EventBus::default());
    if !debug {
        vm.state.lock().unwrap().extension_rpcs.clear();
    }
    vm.set_custom(move |m, p| {
        let ok = |r: Value| Some(Ok(json!({"type": "_extensionType", "method": m, "result": r})));
        match m {
            "ext.flutter.inspector.getRootWidgetTree" if !new_tree_api => {
                Some(Err((-32601, "Method not found".into())))
            }
            "ext.flutter.inspector.getRootWidgetTree" if p["isSummaryTree"] == "false" => ok(deep_tree(300)),
            "ext.flutter.inspector.getRootWidgetTree"
            | "ext.flutter.inspector.getRootWidgetSummaryTree"
            | "ext.flutter.inspector.getRootWidget" => ok(tree()),
            "ext.flutter.inspector.getProperties" => {
                ok(json!([{"name": "title", "description": "\"Demo\"", "level": "info"}]))
            }
            "ext.flutter.inspector.getLayoutExplorerNode" => ok(json!({"size": {"width": "390.0", "height": "844.0"},
                "constraints": {"minWidth": "0.0", "maxWidth": "390.0", "minHeight": "0.0", "maxHeight": "Infinity"}})),
            "ext.flutter.inspector.screenshot" => ok(json!("iVBORw0KGgo=")),
            "ext.flutter.inspector.getSelectedSummaryWidget" => ok(tree()["children"][0].clone()),
            "ext.flutter.inspector.show" => ok(json!({"enabled": "true"})),
            m if m.starts_with("ext.flutter.inspector.") => ok(json!(true)),
            _ => None,
        }
    });
    let sessions = SessionService::new(Arc::new(VmServiceGatewayImpl::default()), bus.clone(), Duration::from_secs(5));
    let channels: Arc<dyn VmChannels> = sessions.clone();
    let insp = InspectorService::new(Arc::new(VmInspectorGateway::new(channels)), bus.clone());
    let (events, bridge) = (Arc::new(Mutex::new(vec![])), Arc::new(Mutex::new(vec![])));
    let mut sub = bus.subscribe();
    let (e, b) = (events.clone(), bridge.clone());
    tokio::spawn(async move {
        while let Some(ev) = sub.next().await {
            if let Some(x) = as_event::<InspectorEvent>(&ev) {
                e.lock().unwrap().push(x.clone());
            }
            if let Some(x @ BridgeEvent::SourceLocationRequested { .. }) = as_event::<BridgeEvent>(&ev) {
                b.lock().unwrap().push(x.clone());
            }
        }
    });
    sessions.start();
    insp.start();
    let id = SessionId("a".into());
    bus.publish(BridgeEvent::SessionStarted { session_id: id.clone(), name: "a".into(), workspace_folder: None });
    bus.publish(BridgeEvent::VmServiceUriReceived { session_id: id.clone(), uri: vm.uri.clone() });
    wait_until("connected", || async {
        sessions.current().sessions.first().is_some_and(|s| s.status == SessionStatus::Connected)
    })
    .await;
    let r = Rig { vm, insp, events, bridge, id };
    if debug {
        wait_until("tree", || async { r.insp.view(&r.id).root.is_some() }).await;
        wait_until("listening", || async { r.vm.calls_of("streamListen").iter().any(|c| c["streamId"] == "Debug") })
            .await;
    }
    r
}

fn position(vm: &FakeVm, pred: impl Fn(&(String, Value)) -> bool) -> Option<usize> {
    vm.state.lock().unwrap().calls.iter().position(pred)
}

#[tokio::test]
async fn spec_0009_ca_01_connecting_loads_a_tree_with_the_projects_material_app() {
    let r = rig(true, true).await;
    let loaded = r.events.lock().unwrap().iter().find_map(|e| match e {
        InspectorEvent::WidgetTreeLoaded { root, .. } => Some(root.clone()),
        _ => None,
    });
    let root = loaded.expect("WidgetTreeLoaded");
    assert_eq!((root.widget_runtime_type.as_str(), root.created_by_local_project), ("MaterialApp", true));
    let call = &r.vm.calls_of("ext.flutter.inspector.getRootWidgetTree")[0];
    assert_eq!(
        (&call["isolateId"], &call["groupName"], &call["isSummaryTree"], &call["withPreviews"]),
        (&json!("isolates/1"), &json!("flask.inspector.1"), &json!("true"), &json!("false"))
    );
}

#[tokio::test]
async fn spec_0009_ca_02_without_get_root_widget_tree_the_summary_tree_extension_is_used() {
    let r = rig(false, true).await;
    let calls = r.vm.calls_of("ext.flutter.inspector.getRootWidgetSummaryTree");
    assert_eq!(calls[0]["objectGroup"], "flask.inspector.1");
    assert_eq!(r.insp.view(&r.id).root.unwrap().value_id, "inspector-1");
}

#[tokio::test]
async fn spec_0009_ca_03_previous_group_is_disposed_after_the_next_tree_loads() {
    let r = rig(true, true).await;
    assert!(r.vm.calls_of("ext.flutter.inspector.disposeGroup").is_empty());
    r.insp.load(&r.id).await;
    let tree2 = position(&r.vm, |(m, p)| {
        m == "ext.flutter.inspector.getRootWidgetTree" && p["groupName"] == "flask.inspector.2"
    });
    let dispose1 =
        position(&r.vm, |(m, p)| m == "ext.flutter.inspector.disposeGroup" && p["objectGroup"] == "flask.inspector.1");
    assert!(tree2.unwrap() < dispose1.expect("group 1 disposed"));
}

#[tokio::test]
async fn spec_0009_ca_05_selecting_a_node_syncs_and_fetches_with_its_value_id() {
    let r = rig(true, true).await;
    r.insp.select(&r.id, "inspector-2").await;
    assert_eq!(r.vm.calls_of("ext.flutter.inspector.setSelectionById")[0]["arg"], "inspector-2");
    assert_eq!(r.vm.calls_of("ext.flutter.inspector.getProperties")[0]["arg"], "inspector-2");
    assert_eq!(r.vm.calls_of("ext.flutter.inspector.getLayoutExplorerNode")[0]["id"], "inspector-2");
    let v = r.insp.view(&r.id);
    let Some(Fetch::Ready(d)) = v.details else { panic!("details not ready") };
    assert_eq!(d.properties[0].name, "title");
    assert!(d.layout.unwrap().constraints.unwrap().max_height.is_infinite());
    assert!(matches!(v.preview, Some(Fetch::Ready(_))));
    assert!(
        r.events
            .lock()
            .unwrap()
            .iter()
            .any(|e| matches!(e, InspectorEvent::WidgetSelected { value_id, .. } if value_id == "inspector-2"))
    );
}

#[tokio::test]
async fn spec_0009_ca_07_select_mode_switch_calls_show_with_enabled_true() {
    let r = rig(true, true).await;
    r.insp.set_select_mode(&r.id, true).await;
    assert_eq!(r.vm.calls_of("ext.flutter.inspector.show").last().unwrap()["enabled"], "true");
    assert!(r.insp.view(&r.id).select_mode);
}

#[tokio::test]
async fn spec_0009_ca_08_inspect_event_selects_the_widget_the_app_returns() {
    let r = rig(true, true).await;
    r.vm.push_event("Debug", json!({"kind": "PauseBreakpoint"})); // not ours: ignored
    r.vm.push_event("Debug", json!({"kind": "Inspect", "inspectee": {"type": "@Instance"}}));
    wait_until("selected", || async { r.insp.view(&r.id).selected_id.as_deref() == Some("inspector-2") }).await;
    assert_eq!(r.vm.calls_of("ext.flutter.inspector.getSelectedSummaryWidget").len(), 1);
}

#[tokio::test]
async fn spec_0009_ca_08_inspect_never_sends_the_current_selection_as_arg() {
    // A valueId is an Element; the framework casts `arg` to DiagnosticsNode and throws in the app.
    let r = rig(true, true).await;
    r.insp.select(&r.id, "inspector-1").await;
    r.vm.push_event("Debug", json!({"kind": "Inspect", "inspectee": {"type": "@Instance"}}));
    wait_until("asked", || async { !r.vm.calls_of("ext.flutter.inspector.getSelectedSummaryWidget").is_empty() }).await;
    assert!(r.vm.calls_of("ext.flutter.inspector.getSelectedSummaryWidget")[0].get("arg").is_none());
}

#[tokio::test]
async fn spec_0009_ca_09_double_click_on_a_node_requests_its_creation_location() {
    let r = rig(true, true).await;
    r.insp.open_in_editor(&r.id, "inspector-1");
    wait_until("requested", || async { !r.bridge.lock().unwrap().is_empty() }).await;
    let BridgeEvent::SourceLocationRequested { location, .. } = &r.bridge.lock().unwrap()[0] else { unreachable!() };
    assert_eq!((location.uri.as_str(), location.line, location.column), ("file:///p/lib/main.dart", 12, Some(5)));
}

#[tokio::test]
async fn spec_0009_ca_10_profile_session_calls_no_inspector_extension() {
    let r = rig(true, false).await;
    r.insp.load(&r.id).await;
    r.insp.set_select_mode(&r.id, true).await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(!r.vm.methods().iter().any(|m| m.starts_with("ext.flutter.inspector.")));
    let v = r.insp.view(&r.id);
    assert!(!v.debug && v.root.is_none());
}

#[tokio::test]
async fn spec_0009_ca_11_hot_reload_reloads_the_tree_with_a_new_generation() {
    let r = rig(true, true).await;
    assert_eq!(r.insp.view(&r.id).generation, 1);
    r.vm.push_event("Isolate", json!({"kind": "IsolateReload", "isolate": isolate("isolates/1", "main")}));
    wait_until("generation 2", || async { r.insp.view(&r.id).generation == 2 }).await;
}

#[tokio::test]
async fn spec_0009_no_execution_control_method_is_called() {
    let r = rig(true, true).await;
    r.insp.select(&r.id, "inspector-2").await;
    r.insp.set_select_mode(&r.id, true).await;
    r.vm.push_event("Debug", json!({"kind": "Inspect"}));
    tokio::time::sleep(Duration::from_millis(50)).await;
    let forbidden = ["pause", "resume", "kill", "reloadSources", "addBreakpoint", "setIsolatePauseMode"];
    assert!(!r.vm.methods().iter().any(|m| forbidden.contains(&m.as_str())));
}

#[tokio::test]
async fn spec_0009_full_tree_deeper_than_json_default_limit_loads() {
    let r = rig(true, true).await;
    r.insp.set_summary_only(&r.id, false).await;
    let v = r.insp.view(&r.id);
    assert!(!v.summary_only);
    assert_eq!(v.root.map(|n| n.count()), Some(300));
}

/// Manual: run `flutter run -d macos` in `fixtures/sample_app`, then
/// `FLASK_VM_SERVICE_URI=<ws uri> cargo test --test inspector -- --ignored`.
#[tokio::test]
#[ignore = "needs fixtures/sample_app running in debug"]
async fn spec_0009_ca_01_sample_app_tree_has_a_local_material_app() {
    let uri = std::env::var("FLASK_VM_SERVICE_URI").expect("FLASK_VM_SERVICE_URI");
    let bus = EventBus::default();
    let sessions = SessionService::new(Arc::new(VmServiceGatewayImpl::default()), bus.clone(), Duration::from_secs(5));
    let channels: Arc<dyn VmChannels> = sessions.clone();
    let insp = InspectorService::new(Arc::new(VmInspectorGateway::new(channels)), bus.clone());
    sessions.start();
    insp.start();
    let id = SessionId("sample_app".into());
    bus.publish(BridgeEvent::SessionStarted {
        session_id: id.clone(),
        name: "sample_app".into(),
        workspace_folder: None,
    });
    bus.publish(BridgeEvent::VmServiceUriReceived { session_id: id.clone(), uri });
    wait_until("tree", || async { insp.view(&id).root.is_some() }).await;
    let root = insp.view(&id).root.unwrap();
    fn has_local_material_app(n: &flask::contexts::inspector::domain::WidgetNode) -> bool {
        (n.widget_runtime_type == "MaterialApp" && n.created_by_local_project)
            || n.children.iter().any(has_local_material_app)
    }
    assert!(has_local_material_app(&root));
}
