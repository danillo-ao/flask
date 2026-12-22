//! SPEC-0006: monitor de memória, ponta a ponta contra um VM Service falso.
mod support;

use flask::contexts::bridge::public::BridgeEvent;
use flask::contexts::memory::application::MemoryService;
use flask::contexts::memory::domain::RetentionState;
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
    bus: EventBus,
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
                {"classRef": {"id": "classes/1", "name": "Foo", "library": {"uri": "package:app/a.dart"}}, "instancesCurrent": n, "bytesCurrent": n * 10},
                {"classRef": {"id": "classes/2", "name": "Gone", "library": {"uri": "package:app/a.dart"}}, "instancesCurrent": 0, "bytesCurrent": 0}]})))
        }
        "getInstances" if p["objectId"] == "classes/2" => Some(Ok(json!({"type": "InstanceSet", "totalCount": 0, "instances": []}))),
        "getInstances" => Some(Ok(json!({"type": "InstanceSet", "totalCount": 4, "instances": [{"type": "@Instance", "id": "objects/42"}]}))),
        "getRetainingPath" => Some(Ok(json!({"type": "RetainingPath", "length": 3, "gcRootType": "isolate_object_store", "elements": [
            {"value": {"type": "@Instance", "class": {"id": "classes/1", "name": "Foo"}}},
            {"value": {"type": "@Instance", "class": {"id": "classes/3", "name": "_List"}}, "parentListIndex": 0},
            {"value": {"type": "@Instance", "class": {"id": "classes/7", "name": "FooCache"}}, "parentField": "_items"}]}))),
        "getObject" => Some(Ok(json!({"type": "Class", "location": {"script": {"uri": "package:app/cache.dart"}, "line": 12, "column": 7}}))),
        _ => None,
    });
    let sessions = SessionService::new(Arc::new(VmServiceGatewayImpl::default()), bus.clone(), Duration::from_secs(5));
    let channels: Arc<dyn VmChannels> = sessions.clone();
    let mem = MemoryService::new(Arc::new(VmMemoryGateway::new(channels)), bus.clone(), Duration::from_millis(30));
    sessions.start();
    mem.start();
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
    Rig { vm, bus, mem, id }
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

fn retention(r: &Rig, snapshot: u32, class: &str) -> Option<RetentionState> {
    r.mem.view(&r.id).snapshots.iter().find(|s| s.id == snapshot)?.retention.get(class).cloned()
}

#[tokio::test]
async fn spec_0032_ca_01_asks_one_instance_then_its_path_of_16() {
    let r = rig(false).await;
    r.mem.capture_snapshot(&r.id, false).await;
    let profile = r.mem.view(&r.id).snapshots[0].id;
    r.mem.show_retention(&r.id, profile, "classes/1").await;
    let get = &r.vm.calls_of("getInstances")[0];
    assert_eq!((get["objectId"].as_str(), get["limit"].as_i64()), (Some("classes/1"), Some(1)));
    let path = &r.vm.calls_of("getRetainingPath")[0];
    assert_eq!((path["targetId"].as_str(), path["limit"].as_i64()), (Some("objects/42"), Some(16)));
    let Some(RetentionState::Found(p)) = retention(&r, profile, "classes/1") else { panic!("no path") };
    assert_eq!(p.first_retainer(), "FooCache");
    assert!(!p.truncated);
}

#[tokio::test]
async fn spec_0032_ca_02_no_live_instance_skips_the_path() {
    let r = rig(false).await;
    r.mem.capture_snapshot(&r.id, false).await;
    let profile = r.mem.view(&r.id).snapshots[0].id;
    r.mem.show_retention(&r.id, profile, "classes/2").await;
    assert_eq!(retention(&r, profile, "classes/2"), Some(RetentionState::NoInstances));
    assert!(r.vm.calls_of("getRetainingPath").is_empty());
}

#[tokio::test]
async fn spec_0032_ca_06_and_07_retention_stays_in_its_profile_and_no_heap_snapshot() {
    let r = rig(false).await;
    let mut sub = r.bus.subscribe();
    r.mem.capture_snapshot(&r.id, false).await;
    let first = r.mem.view(&r.id).snapshots[0].id;
    r.mem.show_retention(&r.id, first, "classes/1").await;
    r.mem.open_class(&r.id, "classes/7").await;
    r.mem.capture_snapshot(&r.id, true).await;
    let snaps = r.mem.view(&r.id).snapshots;
    assert_eq!((snaps[0].retention.len(), snaps[1].retention.len()), (1, 0));
    assert!(!r.vm.methods().iter().any(|m| m == "requestHeapSnapshot"));
    let opened = tokio::time::timeout(Duration::from_secs(3), async {
        while let Some(e) = sub.next().await {
            if let Some(BridgeEvent::SourceLocationRequested { location, .. }) = e.downcast_ref::<BridgeEvent>() {
                return location.clone();
            }
        }
        panic!("bus closed")
    })
    .await
    .unwrap();
    assert_eq!((opened.uri.as_str(), opened.line), ("package:app/cache.dart", 12));
}
