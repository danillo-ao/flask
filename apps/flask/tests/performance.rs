//! SPEC-0007: performance de frames, ponta a ponta contra um VM Service falso.
mod support;

use flask::contexts::bridge::public::BridgeEvent;
use flask::contexts::performance::application::{FrameTrace, PerformanceService};
use flask::contexts::performance::domain::Overlay;
use flask::contexts::performance::infrastructure::VmPerformanceGateway;
use flask::contexts::session::application::{SessionService, SessionStatus, VmChannels};
use flask::contexts::session::infrastructure::VmServiceGatewayImpl;
use flask::shared_kernel::{EventBus, SessionId};
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::Duration;
use support::{FakeVm, wait_until};

struct Rig {
    vm: FakeVm,
    perf: Arc<PerformanceService>,
    id: SessionId,
}

/// `fps`: `None` makes `_flutter.getDisplayRefreshRate` fail. `debug_paint`: whether the extension is registered.
async fn rig(fps: Option<f64>, debug_paint: bool) -> Rig {
    let (vm, bus) = (FakeVm::start().await, EventBus::default());
    vm.set_custom(move |m, p| match m {
        "_flutter.listViews" => Some(Ok(json!({"type": "FlutterViewList", "views": [{"type": "FlutterView", "id": "_flutterView/1"}]}))),
        "_flutter.getDisplayRefreshRate" => {
            Some(fps.map(|f| json!({"type": "DisplayRefreshRate", "fps": f})).ok_or((-32000, "no view".into())))
        }
        "setVMTimelineFlags" => Some(Ok(json!({"type": "Success"}))),
        "getVMTimeline" => Some(Ok(json!({"type": "Timeline", "traceEvents": [
            {"ph": "X", "name": "Build", "cat": "Dart", "tid": 1, "ts": p["timeOriginMicros"], "dur": 1500}]}))),
        "ext.flutter.debugPaint" if !debug_paint => Some(Err((-32601, "Method not found".into()))),
        m if m.starts_with("ext.flutter.") => {
            Some(Ok(json!({"type": "_extensionType", "method": m, "enabled": p.get("enabled").cloned().unwrap_or(json!("false"))})))
        }
        _ => None,
    });
    let sessions = SessionService::new(Arc::new(VmServiceGatewayImpl::default()), bus.clone(), Duration::from_secs(5));
    let channels: Arc<dyn VmChannels> = sessions.clone();
    let perf = PerformanceService::new(Arc::new(VmPerformanceGateway::new(channels)), bus.clone());
    sessions.start();
    perf.start();
    let id = SessionId("a".into());
    bus.publish(BridgeEvent::SessionStarted { session_id: id.clone(), name: "a".into(), workspace_folder: None });
    bus.publish(BridgeEvent::VmServiceUriReceived { session_id: id.clone(), uri: vm.uri.clone() });
    wait_until("connected", || async {
        sessions.current().sessions.first().is_some_and(|s| s.status == SessionStatus::Connected)
    })
    .await;
    wait_until("probed", || async { r_overlays_read(&vm) }).await;
    wait_until("listening", || async { vm.calls_of("streamListen").iter().any(|c| c["streamId"] == "Extension") })
        .await;
    Rig { vm, perf, id }
}

fn r_overlays_read(vm: &FakeVm) -> bool {
    vm.methods().iter().any(|m| m == "ext.flutter.profileWidgetBuilds")
}

fn frame_event(number: i64, build: i64) -> Value {
    json!({"kind": "Extension", "extensionKind": "Flutter.Frame", "extensionData": {
        "number": number, "startTime": 1_000_000 + number * 16_000, "elapsed": 16_000,
        "build": build, "raster": 3_000, "vsyncOverhead": 100}})
}

#[tokio::test]
async fn spec_0007_ca_02_detected_120_hz_makes_a_9_ms_build_jank() {
    let r = rig(Some(120.0), true).await;
    wait_until("rate", || async { r.perf.view(&r.id).refresh_rate.hz() == 120.0 }).await;
    r.vm.push_event("Extension", frame_event(1, 9_000));
    wait_until("frame", || async { r.perf.view(&r.id).stats.jank_count == 1 }).await;
    assert_eq!(r.vm.calls_of("setVMTimelineFlags")[0]["recordedStreams"], json!(["Dart", "Embedder", "GC"]));
}

#[tokio::test]
async fn spec_0007_ca_03_refresh_rate_error_falls_back_to_60_hz() {
    let r = rig(None, true).await;
    assert!(!r.vm.calls_of("_flutter.getDisplayRefreshRate").is_empty());
    assert_eq!(r.perf.view(&r.id).refresh_rate.hz(), 60.0);
}

#[tokio::test]
async fn spec_0007_ca_04_frame_event_with_repeated_number_replaces_the_first() {
    let r = rig(Some(60.0), true).await;
    r.vm.push_event("Extension", frame_event(10, 1_000));
    r.vm.push_event("Extension", frame_event(10, 2_000));
    r.vm.push_event(
        "Extension",
        json!({"kind": "Extension", "extensionKind": "Flutter.Navigation", "extensionData": {}}),
    );
    wait_until("replaced", || async { r.perf.view(&r.id).frames.first().is_some_and(|f| f.build == 2_000) }).await;
    assert_eq!(r.perf.view(&r.id).frames.len(), 1);
}

#[tokio::test]
async fn spec_0007_ca_08_selecting_a_frame_asks_the_timeline_of_its_interval() {
    let r = rig(Some(60.0), true).await;
    r.vm.push_event("Extension", frame_event(5, 1_000));
    wait_until("frame", || async { !r.perf.view(&r.id).frames.is_empty() }).await;
    r.perf.select_frame(&r.id, 5).await;
    let call = &r.vm.calls_of("getVMTimeline")[0];
    assert_eq!((call["timeOriginMicros"].as_i64(), call["timeExtentMicros"].as_i64()), (Some(1_080_000), Some(16_000)));
    let Some((5, FrameTrace::Ready(t))) = r.perf.view(&r.id).selected else { panic!("trace not ready") };
    assert_eq!((t.events[0].name.as_str(), t.events[0].duration), ("Build", 1_500));
}

#[tokio::test]
async fn spec_0007_ca_09_switching_the_performance_overlay_on_calls_the_extension() {
    let r = rig(Some(60.0), true).await;
    assert_eq!(r.perf.view(&r.id).overlays.performance_overlay, Some(false));
    r.perf.set_overlay(&r.id, Overlay::PerformanceOverlay, true).await;
    let calls = r.vm.calls_of("ext.flutter.showPerformanceOverlay");
    assert_eq!(calls.last().unwrap()["enabled"], "true");
    assert_eq!(r.perf.view(&r.id).overlays.performance_overlay, Some(true));
}

#[tokio::test]
async fn spec_0007_ca_10_unregistered_debug_paint_leaves_its_switch_disabled() {
    let r = rig(Some(60.0), false).await;
    wait_until("overlays", || async { r.perf.view(&r.id).overlays.repaint_rainbow.is_some() }).await;
    let o = r.perf.view(&r.id).overlays;
    assert_eq!((o.debug_paint, o.repaint_rainbow), (None, Some(false)));
    // The initial read never changes the app's state.
    assert!(r.vm.calls_of("ext.flutter.repaintRainbow").iter().all(|c| c.get("enabled").is_none()));
}

#[tokio::test]
async fn spec_0007_ca_11_frames_received_while_paused_are_discarded() {
    let r = rig(Some(60.0), true).await;
    r.perf.set_paused(&r.id, true);
    r.vm.push_event("Extension", frame_event(1, 1_000));
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(r.perf.view(&r.id).frames.is_empty());
    r.perf.set_paused(&r.id, false);
    r.vm.push_event("Extension", frame_event(2, 1_000));
    wait_until("frame", || async { r.perf.view(&r.id).frames.len() == 1 }).await;
    assert_eq!(r.perf.view(&r.id).frames[0].number, 2);
}

#[tokio::test]
async fn spec_0007_clear_drops_retained_frames() {
    let r = rig(Some(60.0), true).await;
    r.vm.push_event("Extension", frame_event(1, 1_000));
    wait_until("frame", || async { !r.perf.view(&r.id).frames.is_empty() }).await;
    r.perf.clear(&r.id);
    assert!(r.perf.view(&r.id).frames.is_empty());
}

#[tokio::test]
async fn spec_0007_no_execution_control_method_is_called() {
    let r = rig(Some(60.0), true).await;
    r.perf.set_overlay(&r.id, Overlay::DebugPaint, true).await;
    let forbidden = ["pause", "resume", "kill", "reloadSources", "addBreakpoint", "setIsolatePauseMode"];
    assert!(!r.vm.methods().iter().any(|m| forbidden.contains(&m.as_str())));
}

/// Manual: run `flutter run --profile -d macos --dart-define=FLASK_SCREEN=jank` in `fixtures/sample_app`,
/// then `FLASK_VM_SERVICE_URI=<ws uri> cargo test --test performance -- --ignored`.
#[tokio::test]
#[ignore = "needs fixtures/sample_app running in profile on the jank screen"]
async fn spec_0007_ca_07_sample_app_jank_screen_shows_a_jank_frame_within_1_s() {
    let uri = std::env::var("FLASK_VM_SERVICE_URI").expect("FLASK_VM_SERVICE_URI");
    let bus = EventBus::default();
    let sessions = SessionService::new(Arc::new(VmServiceGatewayImpl::default()), bus.clone(), Duration::from_secs(5));
    let channels: Arc<dyn VmChannels> = sessions.clone();
    let perf = PerformanceService::new(Arc::new(VmPerformanceGateway::new(channels)), bus.clone());
    sessions.start();
    perf.start();
    let id = SessionId("sample_app".into());
    bus.publish(BridgeEvent::SessionStarted { session_id: id.clone(), name: "sample_app".into(), workspace_folder: None });
    bus.publish(BridgeEvent::VmServiceUriReceived { session_id: id.clone(), uri });
    wait_until("connected", || async {
        sessions.current().sessions.first().is_some_and(|s| s.status == SessionStatus::Connected)
    })
    .await;
    let start = std::time::Instant::now();
    wait_until("jank frame", || async { perf.view(&id).stats.jank_count > 0 }).await;
    assert!(start.elapsed() <= Duration::from_secs(1), "first jank frame after {:?}", start.elapsed());
}
