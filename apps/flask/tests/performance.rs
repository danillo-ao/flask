//! SPEC-0007: performance de frames, ponta a ponta contra um VM Service falso.
mod support;

use flask::contexts::bridge::public::BridgeEvent;
use flask::contexts::performance::application::ExportStatus;
use flask::contexts::performance::application::{FrameTrace, PerformanceService};
use flask::contexts::performance::domain::{Overlay, TracingOption};
use flask::contexts::performance::infrastructure::VmPerformanceGateway;
use flask::contexts::session::application::{SessionService, SessionStatus, VmChannels};
use flask::contexts::session::infrastructure::VmServiceGatewayImpl;
use flask::shared_kernel::AtomicFile;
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

/// `fps`: `None` makes `_flutter.getDisplayRefreshRate` fail. `debug_paint`: whether the extension is
/// registered, which is also what makes the session debug (without it the app is in profile).
async fn rig(fps: Option<f64>, debug_paint: bool) -> Rig {
    let (vm, bus) = (FakeVm::start().await, EventBus::default());
    if !debug_paint {
        vm.state.lock().unwrap().extension_rpcs.clear();
    }
    vm.set_custom(move |m, p| match m {
        "_flutter.listViews" => Some(Ok(json!({"type": "FlutterViewList", "views": [{"type": "FlutterView", "id": "_flutterView/1"}]}))),
        "_flutter.getDisplayRefreshRate" => {
            Some(fps.map(|f| json!({"type": "DisplayRefreshRate", "fps": f})).ok_or((-32000, "no view".into())))
        }
        "setVMTimelineFlags" => Some(Ok(json!({"type": "Success"}))),
        "getVMTimeline" => Some(Ok(json!({"type": "Timeline", "traceEvents": [
            {"ph": "X", "name": "Build", "cat": "Dart", "tid": 1, "ts": p["timeOriginMicros"], "dur": 1500},
            {"ph": "X", "name": "BUILD", "cat": "Dart", "tid": 1, "ts": p["timeOriginMicros"].as_i64().unwrap_or(0) + 2_000, "dur": 5_000},
            {"ph": "X", "name": "HomeScreen", "cat": "Dart", "tid": 1, "ts": p["timeOriginMicros"].as_i64().unwrap_or(0) + 2_000, "dur": 4_000}]}))),
        "ext.flutter.debugPaint" if !debug_paint => Some(Err((-32601, "Method not found".into()))),
        m if m.starts_with("ext.flutter.") => {
            Some(Ok(json!({"type": "_extensionType", "method": m, "enabled": p.get("enabled").cloned().unwrap_or(json!("false"))})))
        }
        _ => None,
    });
    let sessions = SessionService::new(Arc::new(VmServiceGatewayImpl::default()), bus.clone(), Duration::from_secs(5));
    let channels: Arc<dyn VmChannels> = sessions.clone();
    let perf =
        PerformanceService::new(Arc::new(VmPerformanceGateway::new(channels)), Arc::new(AtomicFile), bus.clone());
    sessions.start();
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
    wait_until("probed", || async { perf.view(&id).overlays.repaint_rainbow.is_some() }).await;
    wait_until("listening", || async { vm.calls_of("streamListen").iter().any(|c| c["streamId"] == "Extension") })
        .await;
    Rig { vm, perf, id }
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

/// Manual: run a Flutter app in profile (`flutter run --profile -d macos`) on a screen that keeps
/// missing frames, then `FLASK_VM_SERVICE_URI=<ws uri> cargo test --test performance -- --ignored`.
#[tokio::test]
#[ignore = "needs a Flutter app running in profile on a janky screen"]
async fn spec_0007_ca_07_running_app_jank_screen_shows_a_jank_frame_within_1_s() {
    let uri = std::env::var("FLASK_VM_SERVICE_URI").expect("FLASK_VM_SERVICE_URI");
    let bus = EventBus::default();
    let sessions = SessionService::new(Arc::new(VmServiceGatewayImpl::default()), bus.clone(), Duration::from_secs(5));
    let channels: Arc<dyn VmChannels> = sessions.clone();
    let perf =
        PerformanceService::new(Arc::new(VmPerformanceGateway::new(channels)), Arc::new(AtomicFile), bus.clone());
    sessions.start();
    perf.start();
    let id = SessionId("running_app".into());
    bus.publish(BridgeEvent::SessionStarted {
        session_id: id.clone(),
        name: "running_app".into(),
        workspace_folder: None,
        device_name: None,
    });
    bus.publish(BridgeEvent::VmServiceUriReceived { session_id: id.clone(), uri });
    wait_until("connected", || async {
        sessions.current().sessions.first().is_some_and(|s| s.status == SessionStatus::Connected)
    })
    .await;
    let start = std::time::Instant::now();
    wait_until("jank frame", || async { perf.view(&id).stats.jank_count > 0 }).await;
    assert!(start.elapsed() <= Duration::from_secs(1), "first jank frame after {:?}", start.elapsed());
}

fn rebuilt_event(events: Value, new_locations: Value) -> Value {
    json!({"kind": "Extension", "extensionKind": "Flutter.RebuiltWidgets",
        "extensionData": {"startTime": 0, "events": events, "newLocations": new_locations}})
}

#[tokio::test]
async fn spec_0010_ca_01_widget_builds_on_turns_user_widget_builds_off_first() {
    let r = rig(Some(60.0), true).await;
    r.perf.set_tracing(&r.id, TracingOption::UserWidgetBuilds, true).await;
    r.perf.set_tracing(&r.id, TracingOption::WidgetBuilds, true).await;
    let order: Vec<(String, Value)> =
        r.vm.state
            .lock()
            .unwrap()
            .calls
            .iter()
            .filter(|(m, p)| m.starts_with("ext.flutter.profile") && p.get("enabled").is_some())
            .map(|(m, p)| (m.clone(), p["enabled"].clone()))
            .collect();
    assert_eq!(
        order,
        [
            ("ext.flutter.profileUserWidgetBuilds".to_string(), json!("true")),
            ("ext.flutter.profileUserWidgetBuilds".to_string(), json!("false")),
            ("ext.flutter.profileWidgetBuilds".to_string(), json!("true")),
        ]
    );
    let v = r.perf.view(&r.id);
    assert_eq!((v.tracing.widget_builds, v.tracing.user_widget_builds), (Some(true), Some(false)));
    // The build counts overlay is the same extension.
    assert_eq!(v.overlays.widget_build_counts, Some(true));
}

#[tokio::test]
async fn spec_0010_ca_02_layouts_switch_calls_the_extension() {
    let r = rig(Some(60.0), true).await;
    assert_eq!(r.perf.view(&r.id).tracing.layouts, Some(false));
    r.perf.set_tracing(&r.id, TracingOption::Layouts, true).await;
    assert_eq!(r.vm.calls_of("ext.flutter.profileRenderObjectLayouts").last().unwrap()["enabled"], "true");
    assert_eq!(r.perf.view(&r.id).tracing.layouts, Some(true));
}

#[tokio::test]
async fn spec_0010_ca_03_ca_04_rebuilt_widgets_events_fill_the_table() {
    let r = rig(Some(60.0), true).await;
    r.perf.set_rebuild_counting(&r.id, true).await;
    assert_eq!(r.vm.calls_of("ext.flutter.inspector.trackRebuildDirtyWidgets").last().unwrap()["enabled"], "true");
    r.vm.push_event(
        "Extension",
        rebuilt_event(json!([1, 3, 2, 1]), json!({"file:///p/lib/a.dart": [1, 10, 4, 2, 20, 8]})),
    );
    r.vm.push_event("Extension", rebuilt_event(json!([1, 2]), json!({})));
    wait_until("rebuilds", || async { r.perf.view(&r.id).rebuilds.first().is_some_and(|row| row.total == 5) }).await;
    let rows = r.perf.view(&r.id).rebuilds;
    assert_eq!((rows[0].id, rows[0].last_frame, rows[1].id, rows[1].last_frame), (1, 2, 2, 0));
    assert_eq!(rows[1].location.as_ref().map(|l| l.location.line), Some(20));
    // Off keeps the numbers; "Zerar" drops them.
    r.perf.set_rebuild_counting(&r.id, false).await;
    assert_eq!(r.perf.view(&r.id).rebuilds.len(), 2);
    r.perf.reset_rebuilds(&r.id);
    assert!(r.perf.view(&r.id).rebuilds.is_empty());
}

#[tokio::test]
async fn spec_0010_ca_08_export_asks_the_timeline_of_every_retained_frame_and_writes_it() {
    let r = rig(Some(60.0), true).await;
    r.vm.push_event(
        "Extension",
        json!({"kind": "Extension", "extensionKind": "Flutter.Frame", "extensionData": {
        "number": 1, "startTime": 1_000, "elapsed": 400, "build": 100, "raster": 100}}),
    );
    r.vm.push_event(
        "Extension",
        json!({"kind": "Extension", "extensionKind": "Flutter.Frame", "extensionData": {
        "number": 2, "startTime": 9_000, "elapsed": 500, "build": 100, "raster": 100}}),
    );
    wait_until("frames", || async { r.perf.view(&r.id).frames.len() == 2 }).await;
    let path = std::env::temp_dir().join(format!("flask-ca08-{}.json", std::process::id()));
    r.perf.export_timeline(&r.id, path.clone()).await;
    let call = &r.vm.calls_of("getVMTimeline")[0];
    assert_eq!((call["timeOriginMicros"].as_i64(), call["timeExtentMicros"].as_i64()), (Some(1_000), Some(8_500)));
    assert_eq!(r.perf.view(&r.id).export, Some(ExportStatus::Done(path.clone())));
    let written: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(written["traceEvents"][0]["name"], "Build");
    let _ = std::fs::remove_file(path);
}

#[tokio::test]
async fn spec_0010_ca_10_profile_session_never_calls_track_rebuild_dirty_widgets() {
    let r = rig(Some(60.0), false).await;
    r.perf.set_rebuild_counting(&r.id, true).await;
    assert!(r.vm.calls_of("ext.flutter.inspector.trackRebuildDirtyWidgets").is_empty());
    assert!(!r.perf.view(&r.id).rebuilds_enabled);
}

/// Manual: run a Flutter app in debug (`flutter run -d macos`) on a counter screen (the `flutter create`
/// template works), then `FLASK_VM_SERVICE_URI=<ws uri> cargo test --test performance spec_0010_ca_07 -- --ignored`
/// and press the counter's button while the test waits. Use a fresh app: it sends the widget
/// locations only the first time rebuild counting is switched on.
#[tokio::test]
#[ignore = "needs a Flutter app running in debug and a tap on the counter"]
async fn spec_0010_ca_07_running_app_counter_shows_rebuilds_in_the_last_frame() {
    let uri = std::env::var("FLASK_VM_SERVICE_URI").expect("FLASK_VM_SERVICE_URI");
    let bus = EventBus::default();
    let sessions = SessionService::new(Arc::new(VmServiceGatewayImpl::default()), bus.clone(), Duration::from_secs(5));
    let channels: Arc<dyn VmChannels> = sessions.clone();
    let perf =
        PerformanceService::new(Arc::new(VmPerformanceGateway::new(channels)), Arc::new(AtomicFile), bus.clone());
    sessions.start();
    perf.start();
    let id = SessionId("running_app".into());
    bus.publish(BridgeEvent::SessionStarted {
        session_id: id.clone(),
        name: "running_app".into(),
        workspace_folder: None,
        device_name: None,
    });
    bus.publish(BridgeEvent::VmServiceUriReceived { session_id: id.clone(), uri });
    wait_until("connected", || async {
        sessions.current().sessions.first().is_some_and(|s| s.status == SessionStatus::Connected)
    })
    .await;
    tokio::time::sleep(Duration::from_millis(500)).await; // initial switch states
    perf.set_rebuild_counting(&id, true).await;
    // The next frame without rebuilds clears the last frame ~50 ms after the tap: poll fast.
    for _ in 0..3_000 {
        let rows = perf.view(&id).rebuilds;
        if rows
            .iter()
            // Total 1 is the rebuild of everything that switching counting on causes; 2 needs the tap.
            .any(|r| {
                r.last_frame >= 1
                    && r.total >= 2
                    && r.location.as_ref().is_some_and(|l| l.location.uri.ends_with(".dart"))
            })
        {
            return;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    panic!("no rebuild counted for the counter in 30 s: {:?}", perf.view(&id).rebuilds);
}

#[tokio::test]
async fn spec_0010_ca_03_locations_sent_before_the_switch_answers_are_kept() {
    // The app publishes the first event, the only one with locations, before answering the call.
    let r = rig(Some(60.0), true).await;
    r.vm.push_event("Extension", rebuilt_event(json!([1, 3]), json!({"file:///p/lib/a.dart": [1, 10, 4]})));
    wait_until("recorded", || async { !r.perf.view(&r.id).rebuilds.is_empty() }).await;
    assert_eq!(r.perf.view(&r.id).rebuilds[0].location.as_ref().map(|l| l.location.line), Some(10));
}

fn frame_with(number: i64, elapsed: i64) -> Value {
    json!({"kind": "Extension", "extensionKind": "Flutter.Frame", "extensionData": {
        "number": number, "startTime": 1_000_000 + number * 100_000, "elapsed": elapsed,
        "build": elapsed / 2, "raster": 3_000, "vsyncOverhead": 100}})
}

#[tokio::test]
async fn spec_0031_ca_04_with_build_tracing_each_ranked_frame_gets_its_costliest_build_once() {
    let r = rig(Some(60.0), true).await;
    r.perf.set_tracing(&r.id, TracingOption::WidgetBuilds, true).await;
    wait_until("tracing", || async { r.perf.view(&r.id).tracing.widget_builds == Some(true) }).await;
    for n in 1..=3 {
        r.vm.push_event("Extension", frame_with(n, n * 10_000));
    }
    wait_until("builds", || async {
        let v = r.perf.view(&r.id);
        v.slowest.len() == 3 && v.slowest.iter().all(|(_, b)| b.as_ref().is_some_and(|b| b.widget == "HomeScreen"))
    })
    .await;
    assert_eq!(r.perf.view(&r.id).slowest.iter().map(|(f, _)| f.number).collect::<Vec<_>>(), [3, 2, 1]);
    r.vm.push_event("Extension", frame_with(4, 1_000));
    wait_until("four", || async { r.perf.view(&r.id).frames.len() == 4 }).await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(r.vm.calls_of("getVMTimeline").len(), 4, "one fetch per ranked frame");
}

#[tokio::test]
async fn spec_0031_ca_05_without_build_tracing_no_timeline_is_fetched() {
    let r = rig(Some(60.0), true).await;
    for n in 1..=3 {
        r.vm.push_event("Extension", frame_with(n, n * 10_000));
    }
    wait_until("ranked", || async { r.perf.view(&r.id).slowest.len() == 3 }).await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(r.perf.view(&r.id).slowest.iter().all(|(_, b)| b.is_none()));
    assert!(r.vm.calls_of("getVMTimeline").is_empty());
}

#[tokio::test]
async fn spec_0031_ca_06_and_07_a_ranked_frame_opens_like_its_bar_and_clear_empties_the_ranking() {
    let r = rig(Some(60.0), true).await;
    r.vm.push_event("Extension", frame_with(1, 40_000));
    r.vm.push_event("Extension", frame_with(2, 10_000));
    wait_until("ranked", || async { r.perf.view(&r.id).slowest.len() == 2 }).await;
    let worst = r.perf.view(&r.id).slowest[0].0.number;
    r.perf.select_frame(&r.id, worst).await;
    assert!(matches!(r.perf.view(&r.id).selected, Some((1, FrameTrace::Ready(_)))));
    r.perf.clear(&r.id);
    assert!(r.perf.view(&r.id).slowest.is_empty());
}
