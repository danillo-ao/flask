//! SPEC-0005: CPU profiler, ponta a ponta contra um VM Service falso.
mod support;

use flask::contexts::bridge::public::BridgeEvent;
use flask::contexts::cpu_profiler::application::{CpuProfilerService, ProfilerFlag};
use flask::contexts::cpu_profiler::domain::{RecordingState, SamplingPeriod};
use flask::contexts::cpu_profiler::infrastructure::VmCpuGateway;
use flask::contexts::session::application::{SessionService, SessionStatus, VmChannels};
use flask::contexts::session::infrastructure::VmServiceGatewayImpl;
use flask::shared_kernel::{EventBus, SessionId, SourceLocation, as_event};
use serde_json::{Value, json};
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::Duration;
use support::{FakeVm, isolate, wait_until};

struct Rig {
    vm: FakeVm,
    bus: EventBus,
    cpu: Arc<CpuProfilerService>,
    id: SessionId,
}

fn samples() -> Value {
    json!({"type": "CpuSamples", "samplePeriod": 250, "maxStackDepth": 128, "sampleCount": 3,
        "timeOriginMicros": 1000, "timeExtentMicros": 1000,
        "functions": [
            {"resolvedUrl": "package:app/heavy.dart", "function": {"name": "heavy",
                "location": {"script": {"uri": "package:app/heavy.dart"}, "line": 7}}},
            {"resolvedUrl": "package:app/main.dart", "function": {"name": "main"}}],
        "samples": [{"timestamp": 1000, "stack": [0, 1]}, {"timestamp": 1250, "stack": [0, 1]}, {"timestamp": 1500, "stack": [1]}]})
}

async fn rig(profiler_on: bool, max: Duration) -> Rig {
    rig_with(profiler_on, max, samples()).await
}

async fn rig_with(profiler_on: bool, max: Duration, samples: Value) -> Rig {
    let (vm, bus) = (FakeVm::start().await, EventBus::default());
    let clock = Arc::new(AtomicI64::new(1000));
    vm.set_custom(move |m, _| match m {
        "getFlagList" => Some(Ok(json!({"type": "FlagList", "flags": [
            {"name": "profiler", "valueAsString": if profiler_on { "true" } else { "false" }}]}))),
        "getVMTimelineMicros" => {
            Some(Ok(json!({"type": "Timestamp", "timestamp": clock.fetch_add(1000, Ordering::SeqCst).to_string()})))
        }
        "setFlag" | "clearCpuSamples" => Some(Ok(json!({"type": "Success"}))),
        "getCpuSamples" => Some(Ok(samples.clone())),
        _ => None,
    });
    let sessions = SessionService::new(Arc::new(VmServiceGatewayImpl::default()), bus.clone(), Duration::from_secs(5));
    let channels: Arc<dyn VmChannels> = sessions.clone();
    let cpu = CpuProfilerService::new(Arc::new(VmCpuGateway::new(channels)), bus.clone(), max);
    sessions.start();
    cpu.start();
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
    wait_until("flag known", || async { cpu.view(&id).flag != ProfilerFlag::Checking }).await;
    Rig { vm, bus, cpu, id }
}

async fn record(r: &Rig) {
    r.cpu.start_recording(&r.id);
    wait_until("started", || async { r.cpu.view(&r.id).elapsed.is_some() }).await;
}

#[tokio::test]
async fn spec_0005_ca_04_start_applies_period_and_clears_before_marking_the_time() {
    let r = rig(true, Duration::from_secs(60)).await;
    r.cpu.set_period(&r.id, SamplingPeriod::High).unwrap();
    record(&r).await;
    let m = r.vm.methods();
    let at = |name: &str| m.iter().position(|x| x == name).unwrap();
    assert!(at("clearCpuSamples") < m.iter().rposition(|x| x == "getVMTimelineMicros").unwrap());
    assert_eq!(r.vm.calls_of("setFlag").last().unwrap()["value"], "50");
    assert_eq!(r.vm.calls_of("setFlag").last().unwrap()["name"], "profile_period");
    assert!(at("setFlag") < at("clearCpuSamples"));
}

#[tokio::test]
async fn spec_0005_ca_05_stop_fetches_samples_for_the_recorded_interval_and_builds_the_profile() {
    let r = rig(true, Duration::from_secs(60)).await;
    record(&r).await;
    r.cpu.stop_recording(&r.id).await;
    let v = r.cpu.view(&r.id);
    assert_eq!(v.state, RecordingState::Ready);
    let call = &r.vm.calls_of("getCpuSamples")[0];
    // clock: start call returned 1000 (flag read does not tick), stop returned 2000.
    assert_eq!((call["timeOriginMicros"].as_i64(), call["timeExtentMicros"].as_i64()), (Some(1000), Some(1000)));
    let t = v.trees.unwrap();
    assert_eq!(t.top_down.find(&[1]).unwrap().total, 750);
    assert_eq!(t.top_down.find(&[1, 0]).unwrap().self_time, 500);
}

#[tokio::test]
async fn spec_0005_ca_05_a_profile_larger_than_16_mib_keeps_the_session() {
    // A real Flutter app in debug answers with ~17 MiB, mostly the function table.
    let padding = "x".repeat(1_000);
    let functions: Vec<Value> = (0..20_000)
        .map(|i| json!({"resolvedUrl": "package:app/f.dart", "function": {"name": format!("f{i}_{padding}")}}))
        .collect();
    let mut big = samples();
    big["functions"] = Value::Array(functions);
    big["samples"] = json!([{"timestamp": 1000, "stack": [0]}]);
    assert!(big.to_string().len() > 16 << 20);
    let r = rig_with(true, Duration::from_secs(60), big).await;
    record(&r).await;
    r.cpu.stop_recording(&r.id).await;
    let v = r.cpu.view(&r.id);
    assert_eq!(v.state, RecordingState::Ready, "{:?}", v.failure);
    assert_eq!(v.trees.unwrap().profile.functions.len(), 20_000);
}

#[tokio::test]
async fn spec_0005_ca_07_period_cannot_change_while_recording() {
    let r = rig(true, Duration::from_secs(60)).await;
    record(&r).await;
    assert!(r.cpu.set_period(&r.id, SamplingPeriod::Low).is_err());
    assert_eq!(r.cpu.view(&r.id).period, SamplingPeriod::Medium);
}

#[tokio::test]
async fn spec_0005_ca_08_hot_restart_during_recording_fails_it() {
    let r = rig(true, Duration::from_secs(60)).await;
    record(&r).await;
    r.vm.push_event("Isolate", json!({"kind": "IsolateExit", "isolate": isolate("isolates/1", "main")}));
    r.vm.push_event("Isolate", json!({"kind": "IsolateStart", "isolate": isolate("isolates/2", "main")}));
    wait_until("failed", || async { r.cpu.view(&r.id).state == RecordingState::Failed }).await;
    assert_eq!(r.cpu.view(&r.id).failure.as_deref(), Some("isolate reiniciado"));
    let _ = (&r.bus, as_event::<u8>);
}

#[tokio::test]
async fn spec_0005_ca_09_recording_stops_by_itself_at_the_limit() {
    let r = rig(true, Duration::from_millis(150)).await;
    record(&r).await;
    wait_until("auto stop", || async { r.cpu.view(&r.id).state == RecordingState::Ready }).await;
    assert_eq!(r.vm.calls_of("getCpuSamples").len(), 1);
}

#[tokio::test]
async fn spec_0005_ca_10_profiler_flag_is_only_turned_on_after_the_click() {
    let r = rig(false, Duration::from_secs(60)).await;
    assert_eq!(r.cpu.view(&r.id).flag, ProfilerFlag::Off);
    r.cpu.start_recording(&r.id); // refused while off
    assert_eq!(r.cpu.view(&r.id).state, RecordingState::Idle);
    assert!(r.vm.calls_of("setFlag").is_empty());
    r.cpu.enable_profiler(&r.id).await.unwrap();
    let c = r.vm.calls_of("setFlag");
    assert_eq!((c[0]["name"].as_str(), c[0]["value"].as_str()), (Some("profiler"), Some("true")));
    assert_eq!(r.cpu.view(&r.id).flag, ProfilerFlag::On);
}

#[tokio::test]
async fn spec_0005_open_function_asks_the_ide_to_open_the_location() {
    let r = rig(true, Duration::from_secs(60)).await;
    let mut sub = r.bus.subscribe();
    record(&r).await;
    r.cpu.stop_recording(&r.id).await;
    let t = r.cpu.view(&r.id).trees.unwrap();
    r.cpu.open_function(&r.id, &t.profile.functions[0]);
    loop {
        let ev = tokio::time::timeout(Duration::from_secs(2), sub.next()).await.unwrap().unwrap();
        if let Some(BridgeEvent::SourceLocationRequested { location, .. }) = as_event::<BridgeEvent>(&ev) {
            assert_eq!(location, &SourceLocation { uri: "package:app/heavy.dart".into(), line: 7, column: None });
            break;
        }
    }
}
