//! SPEC-0006: monitor de memória, ponta a ponta contra um VM Service falso.
mod support;

use flask::contexts::bridge::public::BridgeEvent;
use flask::contexts::memory::application::MemoryService;
use flask::contexts::memory::infrastructure::VmMemoryGateway;
use flask::contexts::session::application::{SessionService, SessionStatus, VmChannels};
use flask::contexts::session::infrastructure::VmServiceGatewayImpl;
use flask::shared_kernel::{EventBus, SessionId};
use serde_json::json;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use support::{FakeVm, wait_until};

struct Rig {
    vm: FakeVm,
    mem: Arc<MemoryService>,
    id: SessionId,
}

async fn rig(rss_fails: bool) -> Rig {
    let (vm, bus) = (FakeVm::start().await, EventBus::default());
    let growing = Arc::new(AtomicBool::new(false));
    vm.set_custom(move |m, p| match m {
        "getMemoryUsage" => Some(Ok(json!({"type": "MemoryUsage", "heapUsage": 100, "heapCapacity": 200, "externalUsage": 5}))),
        "getProcessMemoryUsage" if rss_fails => Some(Err((-32000, "no rss".into()))),
        "getProcessMemoryUsage" => Some(Ok(json!({"type": "ProcessMemoryUsage", "root": {"size": 999}}))),
        "getAllocationProfile" => {
            let n = if p.get("gc").is_some() || growing.swap(true, Ordering::SeqCst) { 15 } else { 10 };
            Some(Ok(json!({"type": "AllocationProfile", "members": [
                {"classRef": {"name": "Foo", "library": {"uri": "package:app/a.dart"}}, "instancesCurrent": n, "bytesCurrent": n * 10}]})))
        }
        _ => None,
    });
    let sessions = SessionService::new(Arc::new(VmServiceGatewayImpl::default()), bus.clone(), Duration::from_secs(5));
    let channels: Arc<dyn VmChannels> = sessions.clone();
    let mem = MemoryService::new(Arc::new(VmMemoryGateway::new(channels)), bus.clone(), Duration::from_millis(30));
    sessions.start();
    mem.start();
    let id = SessionId("a".into());
    bus.publish(BridgeEvent::SessionStarted { session_id: id.clone(), name: "a".into(), workspace_folder: None });
    bus.publish(BridgeEvent::VmServiceUriReceived { session_id: id.clone(), uri: vm.uri.clone() });
    wait_until("connected", || async {
        sessions.current().sessions.first().is_some_and(|s| s.status == SessionStatus::Connected)
    })
    .await;
    Rig { vm, mem, id }
}

#[tokio::test]
async fn spec_0006_ca_01_connected_session_gets_a_sample_every_cycle() {
    let r = rig(false).await;
    wait_until("samples", || async { r.mem.view(&r.id).samples.len() >= 3 }).await;
    let s = &r.mem.view(&r.id).samples;
    assert_eq!((s[0].heap_usage, s[0].heap_capacity, s[0].external_usage, s[0].rss), (100, 200, 5, Some(999)));
    assert!(s.windows(2).all(|w| w[0].timestamp < w[1].timestamp));
}

#[tokio::test]
async fn spec_0006_ca_04_rss_failure_keeps_the_other_series() {
    let r = rig(true).await;
    wait_until("samples", || async { !r.mem.view(&r.id).samples.is_empty() }).await;
    let s = &r.mem.view(&r.id).samples[0];
    assert_eq!((s.rss, s.heap_usage), (None, 100));
}

#[tokio::test]
async fn spec_0006_ca_05_force_gc_asks_the_vm_for_a_gc_and_marks_it() {
    let r = rig(false).await;
    r.mem.force_gc(&r.id).await;
    assert_eq!(r.vm.calls_of("getAllocationProfile")[0]["gc"], true);
    assert_eq!(r.mem.view(&r.id).gcs.len(), 1);
}

#[tokio::test]
async fn spec_0006_gc_stream_events_become_markers() {
    let r = rig(false).await;
    wait_until("gc watch", || async { !r.vm.calls_of("streamListen").iter().all(|c| c["streamId"] != "GC") }).await;
    r.vm.push_event("GC", json!({"kind": "GC", "reason": "new space", "timestamp": 1234}));
    wait_until("marker", || async { r.mem.view(&r.id).gcs.len() == 1 }).await;
}

#[tokio::test]
async fn spec_0006_ca_08_two_profiles_show_growth_and_ca_09_only_ten_stay() {
    let r = rig(false).await;
    r.mem.capture_snapshot(&r.id, false).await;
    r.mem.capture_snapshot(&r.id, true).await;
    let snaps = r.mem.view(&r.id).snapshots;
    assert_eq!((snaps[0].classes[0].instances, snaps[1].classes[0].instances), (10, 15));
    for _ in 0..10 {
        r.mem.capture_snapshot(&r.id, true).await;
    }
    assert_eq!(r.mem.view(&r.id).snapshots.len(), 10);
}

#[tokio::test]
async fn spec_0006_ca_10_heap_snapshot_is_never_requested() {
    let r = rig(false).await;
    r.mem.force_gc(&r.id).await;
    r.mem.capture_snapshot(&r.id, true).await;
    assert!(!r.vm.methods().iter().any(|m| m == "requestHeapSnapshot"));
}
