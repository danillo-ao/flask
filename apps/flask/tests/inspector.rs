//! SPEC-0009: Flutter inspector, ponta a ponta contra um VM Service falso.
mod support;

use flask::contexts::bridge::public::BridgeEvent;
use flask::contexts::inspector::application::{Fetch, InspectorService};
use flask::contexts::inspector::infrastructure::VmInspectorGateway;
use flask::contexts::inspector::public::InspectorEvent;
use flask::contexts::performance::application::PerformanceService;
use flask::contexts::performance::domain::Overlay;
use flask::contexts::performance::infrastructure::VmPerformanceGateway;
use flask::contexts::performance::public::RebuildCounts;
use flask::contexts::session::application::{SessionService, SessionStatus, VmChannels};
use flask::contexts::session::infrastructure::VmServiceGatewayImpl;
use flask::shared_kernel::{AtomicFile, EventBus, SessionId, SourceLocation, as_event};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use support::{FakeVm, isolate, wait_until};

struct Rig {
    vm: FakeVm,
    insp: Arc<InspectorService>,
    perf: Arc<PerformanceService>,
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
            // Performance's switches (SPEC-0033): the answer echoes the asked state.
            "ext.flutter.debugPaint" | "ext.flutter.inspector.trackRebuildDirtyWidgets" => {
                Some(Ok(json!({"type": "_extensionType", "method": m, "enabled": p.get("enabled").cloned().unwrap_or(json!("false"))})))
            }
            m if m.starts_with("ext.flutter.inspector.") => ok(json!(true)),
            _ => None,
        }
    });
    let sessions = SessionService::new(Arc::new(VmServiceGatewayImpl::default()), bus.clone(), Duration::from_secs(5));
    let channels: Arc<dyn VmChannels> = sessions.clone();
    let perf = PerformanceService::new(
        Arc::new(VmPerformanceGateway::new(channels.clone())),
        Arc::new(AtomicFile),
        bus.clone(),
    );
    let insp = InspectorService::new(Arc::new(VmInspectorGateway::new(channels)), perf.clone(), bus.clone());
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
    perf.start();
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
    let r = Rig { vm, insp, perf, events, bridge, id };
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
    assert!(v.preview.is_none()); // SPEC-0020: only on request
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

/// Connects to a real Flutter app at `FLASK_VM_SERVICE_URI` and waits for the tree.
/// `patience`: how long to wait for the tree.
async fn running_app_session(patience: Duration) -> (Arc<SessionService>, Arc<InspectorService>, SessionId) {
    let uri = std::env::var("FLASK_VM_SERVICE_URI").expect("FLASK_VM_SERVICE_URI");
    let bus = EventBus::default();
    let sessions = SessionService::new(Arc::new(VmServiceGatewayImpl::default()), bus.clone(), Duration::from_secs(5));
    let channels: Arc<dyn VmChannels> = sessions.clone();
    let insp = InspectorService::new(Arc::new(VmInspectorGateway::new(channels)), Arc::new(NoRebuilds), bus.clone());
    sessions.start();
    insp.start();
    let id = SessionId("running_app".into());
    bus.publish(BridgeEvent::SessionStarted {
        session_id: id.clone(),
        name: "running_app".into(),
        workspace_folder: None,
        device_name: None,
    });
    bus.publish(BridgeEvent::VmServiceUriReceived { session_id: id.clone(), uri });
    tokio::time::timeout(patience, async {
        while insp.view(&id).root.is_none() {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("timeout waiting for the widget tree");
    (sessions, insp, id)
}

type Node = flask::contexts::inspector::domain::WidgetNode;

fn find<'a>(n: &'a Node, pred: &dyn Fn(&Node) -> bool) -> Option<&'a Node> {
    if pred(n) { Some(n) } else { n.children.iter().find_map(|c| find(c, pred)) }
}

/// Manual: run any Flutter app built on `MaterialApp` in debug (`flutter run -d macos`), then
/// `FLASK_VM_SERVICE_URI=<ws uri> cargo test --test inspector -- --ignored`.
#[tokio::test]
#[ignore = "needs a Flutter app running in debug"]
async fn spec_0009_ca_01_running_app_tree_has_a_local_material_app() {
    let (_sessions, insp, id) = running_app_session(Duration::from_secs(3)).await;
    let root = insp.view(&id).root.unwrap();
    assert!(find(&root, &|n| n.widget_runtime_type == "MaterialApp" && n.created_by_local_project).is_some());
}

/// Manual, same as above. The topmost local widget is the one the app passes to `runApp` in `main`.
#[tokio::test]
#[ignore = "needs a Flutter app running in debug"]
async fn spec_0018_ca_02_running_app_root_widget_has_its_creation_location_in_main_dart() {
    let (_sessions, insp, id) = running_app_session(Duration::from_secs(3)).await;
    let root = insp.view(&id).root.unwrap();
    let app = find(&root, &|n| n.created_by_local_project).expect("a local-project node");
    let file = &app.creation_location.as_ref().expect("creationLocation").uri;
    assert!(file.ends_with("lib/main.dart"), "{file}");
}

/// Manual: start a Flutter app with `flutter run -d macos --start-paused`, run
/// `FLASK_VM_SERVICE_URI=<ws uri> cargo test --test inspector -- --ignored spec_0019` and resume the app within 60 s.
#[tokio::test]
#[ignore = "needs a Flutter app started paused in debug"]
async fn spec_0019_ca_05_running_app_started_paused_ends_up_debug_with_a_tree() {
    let (sessions, insp, id) = running_app_session(Duration::from_secs(60)).await;
    let mode = sessions.current().sessions.first().and_then(|s| s.build_mode);
    assert_eq!(mode, Some(flask::contexts::session::public::BuildMode::Debug));
    assert!(insp.view(&id).root.is_some());
}

#[tokio::test]
async fn spec_0018_ca_01_the_tree_is_requested_with_full_details() {
    let r = rig(true, true).await;
    let calls = r.vm.calls_of("ext.flutter.inspector.getRootWidgetTree");
    assert!(calls.iter().all(|c| c["fullDetails"] == "true"), "{calls:?}");
}

#[tokio::test]
async fn spec_0019_ca_04_late_debug_paint_loads_the_widget_tree() {
    let r = rig(true, false).await;
    assert!(r.vm.calls_of("ext.flutter.inspector.getRootWidgetTree").is_empty());
    r.vm.state.lock().unwrap().extension_rpcs.push("ext.flutter.debugPaint".into());
    r.vm.push_event(
        "Isolate",
        json!({"kind": "ServiceExtensionAdded", "isolate": isolate("isolates/1", "main"),
            "extensionRPC": "ext.flutter.debugPaint"}),
    );
    wait_until("tree", || async { r.insp.view(&r.id).root.is_some() }).await;
}

#[tokio::test]
async fn spec_0020_ca_01_selecting_a_widget_does_not_call_screenshot() {
    let r = rig(true, true).await;
    r.insp.select(&r.id, "inspector-2").await;
    assert!(r.vm.calls_of("ext.flutter.inspector.screenshot").is_empty());
    assert!(r.insp.view(&r.id).preview.is_none());
}

#[tokio::test]
async fn spec_0020_ca_02_show_preview_calls_screenshot_with_the_selected_value_id() {
    let r = rig(true, true).await;
    r.insp.select(&r.id, "inspector-2").await;
    r.insp.show_preview(&r.id).await;
    let calls = r.vm.calls_of("ext.flutter.inspector.screenshot");
    assert_eq!((calls.len(), &calls[0]["id"]), (1, &json!("inspector-2")));
    assert!(matches!(r.insp.view(&r.id).preview, Some(Fetch::Ready(_))));
}

#[tokio::test]
async fn spec_0020_ca_03_selecting_another_widget_drops_the_preview() {
    let r = rig(true, true).await;
    r.insp.select(&r.id, "inspector-2").await;
    r.insp.show_preview(&r.id).await;
    r.insp.select(&r.id, "inspector-1").await;
    assert!(r.insp.view(&r.id).preview.is_none());
    let calls = r.vm.calls_of("ext.flutter.inspector.screenshot");
    assert_eq!((calls.len(), &calls[0]["id"]), (1, &json!("inspector-2")));
}

#[tokio::test]
async fn spec_0020_ca_04_hot_reload_keeping_the_selection_asks_for_the_preview_again() {
    let r = rig(true, true).await;
    r.insp.select(&r.id, "inspector-2").await;
    r.insp.show_preview(&r.id).await;
    r.vm.push_event("Isolate", json!({"kind": "IsolateReload", "isolate": isolate("isolates/1", "main")}));
    wait_until("second screenshot", || async { r.vm.calls_of("ext.flutter.inspector.screenshot").len() == 2 }).await;
    assert_eq!(r.vm.calls_of("ext.flutter.inspector.screenshot")[1]["id"], "inspector-2");
    wait_until("preview ready", || async { matches!(r.insp.view(&r.id).preview, Some(Fetch::Ready(_))) }).await;
}

#[tokio::test]
async fn spec_0020_ca_04_hot_reload_without_a_preview_shown_does_not_call_screenshot() {
    let r = rig(true, true).await;
    r.insp.select(&r.id, "inspector-2").await;
    r.vm.push_event("Isolate", json!({"kind": "IsolateReload", "isolate": isolate("isolates/1", "main")}));
    wait_until("generation 2", || async { r.insp.view(&r.id).generation == 2 }).await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(r.vm.calls_of("ext.flutter.inspector.screenshot").is_empty());
}

#[tokio::test]
async fn spec_0020_ca_05_no_image_from_the_framework_fails_the_preview() {
    let r = rig(true, true).await;
    r.insp.select(&r.id, "inspector-2").await;
    r.vm.set_custom(|m, _| {
        (m == "ext.flutter.inspector.screenshot")
            .then(|| Ok(json!({"type": "_extensionType", "method": m, "result": null})))
    });
    r.insp.show_preview(&r.id).await;
    assert!(matches!(r.insp.view(&r.id).preview, Some(Fetch::Failed(_))));
    assert_eq!(flask::contexts::inspector::presentation::PREVIEW_UNAVAILABLE, "Prévia indisponível para este widget.");
}

struct NoRebuilds;

impl RebuildCounts for NoRebuilds {
    fn rebuild_count(&self, _: &SessionId, _: &SourceLocation) -> Option<u64> {
        None
    }
}

#[tokio::test]
async fn spec_0033_ca_01_the_inspector_asks_performance_instead_of_calling_the_extensions() {
    let r = rig(true, true).await;
    r.insp.set_debug_paint(&r.id, true);
    r.insp.set_rebuild_counting(&r.id, true);
    wait_until("requests", || async {
        let e = r.events.lock().unwrap();
        e.iter()
            .any(|e| matches!(e, InspectorEvent::OverlayToggleRequested { overlay: Overlay::DebugPaint, on: true, .. }))
            && e.iter().any(|e| matches!(e, InspectorEvent::RebuildCountingToggleRequested { on: true, .. }))
    })
    .await;
    // Performance applies them and the switches follow its report.
    wait_until("applied", || async {
        let v = r.insp.view(&r.id);
        v.debug_paint == Some(true) && v.rebuild_counting
    })
    .await;
    // The inspector's own code never names those extensions.
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/contexts/inspector");
    for f in std::fs::read_dir(dir).unwrap() {
        let text = std::fs::read_to_string(f.unwrap().path()).unwrap();
        assert!(!text.contains("ext.flutter.debugPaint") && !text.contains("trackRebuildDirtyWidgets"));
    }
}

#[tokio::test]
async fn spec_0033_ca_02_debug_paint_switched_on_the_performance_screen_shows_on() {
    let r = rig(true, true).await;
    r.perf.set_overlay(&r.id, Overlay::DebugPaint, true).await;
    wait_until("on", || async { r.insp.view(&r.id).debug_paint == Some(true) }).await;
    r.perf.set_overlay(&r.id, Overlay::DebugPaint, false).await;
    wait_until("off", || async { r.insp.view(&r.id).debug_paint == Some(false) }).await;
}

#[tokio::test]
async fn spec_0033_ca_04_and_05_details_count_the_rebuilds_of_the_creation_location() {
    let r = rig(true, true).await;
    r.perf.set_rebuild_counting(&r.id, true).await;
    wait_until("counting", || async { r.insp.view(&r.id).rebuild_counting }).await;
    // MaterialApp was created at main.dart:12:5 (location id 7).
    r.vm.push_event(
        "Extension",
        json!({"kind": "Extension", "extensionKind": "Flutter.RebuiltWidgets",
        "extensionData": {"startTime": 0, "events": [7, 24], "newLocations": {"file:///p/lib/main.dart": [7, 12, 5]}}}),
    );
    r.insp.select(&r.id, "inspector-1").await;
    wait_until("24", || async { r.insp.view(&r.id).rebuild_count == Some(24) }).await;
    r.perf.reset_rebuilds(&r.id);
    assert_eq!(r.insp.view(&r.id).rebuild_count, Some(0));
}

#[test]
fn spec_0033_ca_07_inspector_sees_performance_only_through_its_public_module() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/contexts/inspector");
    for f in std::fs::read_dir(dir).unwrap() {
        let path = f.unwrap().path();
        let text = std::fs::read_to_string(&path).unwrap();
        for layer in ["domain", "application", "infrastructure", "presentation"] {
            assert!(
                !text.contains(&format!("performance::{layer}")),
                "{} imports performance::{layer}",
                path.display()
            );
        }
    }
}
