//! SPEC-0004: inspetor de network, ponta a ponta contra um VM Service falso.
mod support;

use flask::contexts::bridge::public::BridgeEvent;
use flask::contexts::network::application::{NetworkAvailability, NetworkFilter, NetworkService, StatusClass};
use flask::contexts::network::domain::TransactionStatus;
use flask::contexts::network::infrastructure::VmNetworkGateway;
use flask::contexts::session::application::{SessionService, SessionStatus, VmChannels};
use flask::contexts::session::infrastructure::VmServiceGatewayImpl;
use flask::shared_kernel::{EventBus, SessionId};
use serde_json::{Value, json};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use support::{FakeVm, isolate, wait_until};

const POLL: &str = "ext.dart.io.getHttpProfile";

struct Rig {
    vm: FakeVm,
    bus: EventBus,
    net: Arc<NetworkService>,
    sessions: Arc<SessionService>,
    id: SessionId,
}

async fn rig_with(extensions: &[&str], profile: Arc<Mutex<Vec<Value>>>) -> Rig {
    let (vm, bus) = (FakeVm::start().await, EventBus::default());
    vm.state.lock().unwrap().extension_rpcs = extensions.iter().map(ToString::to_string).collect();
    vm.set_custom(move |m, _| match m {
        POLL => Some(Ok(
            json!({"type": "HttpProfile", "timestamp": 1_000_000, "requests": profile.lock().unwrap().clone()}),
        )),
        "ext.dart.io.httpEnableTimelineLogging" | "ext.dart.io.clearHttpProfile" => {
            Some(Ok(json!({"type": "Success"})))
        }
        _ => None,
    });
    let sessions = SessionService::new(Arc::new(VmServiceGatewayImpl::default()), bus.clone(), Duration::from_secs(5));
    let channels: Arc<dyn VmChannels> = sessions.clone();
    let net = NetworkService::new(
        Arc::new(VmNetworkGateway::new(channels)),
        Arc::new(flask::shared_kernel::AtomicFile),
        bus.clone(),
        Duration::from_millis(50),
    );
    sessions.start();
    net.start();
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
    Rig { vm, bus, net, sessions, id }
}

async fn rig() -> (Rig, Arc<Mutex<Vec<Value>>>) {
    let profile = Arc::new(Mutex::new(vec![]));
    (rig_with(&["ext.flutter.debugPaint", POLL], profile.clone()).await, profile)
}

/// Shaped like `dart:io`: the top-level `endTime` marks the request as sent and the
/// response carries its own end. Without a code, `end` is where the request stopped.
fn req(id: &str, start: i64, end: Option<i64>, code: Option<i64>) -> Value {
    let mut v = json!({"id": id, "method": "GET", "uri": "http://api.test/x", "startTime": start,
        "request": {"headers": {}}});
    match (end, code) {
        (Some(e), Some(c)) => {
            v["endTime"] = json!(start);
            v["response"] = json!({"startTime": start, "endTime": e, "statusCode": c});
        }
        (Some(e), None) => v["endTime"] = json!(e),
        (None, _) => {}
    }
    v
}

#[tokio::test]
async fn spec_0004_ca_01_profiling_is_enabled_on_the_main_isolate() {
    let (r, _) = rig().await;
    wait_until("enable", || async { !r.vm.calls_of("ext.dart.io.httpEnableTimelineLogging").is_empty() }).await;
    let call = &r.vm.calls_of("ext.dart.io.httpEnableTimelineLogging")[0];
    assert_eq!((call["isolateId"].as_str(), call["enabled"].as_str()), (Some("isolates/1"), Some("true")));
}

#[tokio::test]
async fn spec_0004_ca_02_and_05_a_pending_transaction_is_updated_in_place_once_it_completes() {
    let (r, profile) = rig().await;
    *profile.lock().unwrap() = vec![req("1", 100, None, None)];
    wait_until("pending", || async {
        r.net.view(&r.id).transactions.first().is_some_and(|t| t.status == TransactionStatus::Pending)
    })
    .await;
    *profile.lock().unwrap() = vec![req("1", 100, Some(900), Some(200))];
    wait_until("completed", || async {
        r.net.view(&r.id).transactions.first().is_some_and(|t| t.status == TransactionStatus::Completed)
    })
    .await;
    let v = r.net.view(&r.id);
    assert_eq!(
        (v.transactions.len(), v.transactions[0].status_code, v.transactions[0].method.as_str()),
        (1, Some(200), "GET")
    );
}

#[tokio::test]
async fn spec_0004_ca_03_selecting_loads_the_detail_with_the_json_body() {
    let (r, profile) = rig().await;
    r.vm.set_custom(|m, _| match m {
        POLL => Some(Ok(json!({"timestamp": 1, "requests": [{"id": "1", "method": "POST", "uri": "http://a/b", "startTime": 1, "endTime": 1, "response": {"startTime": 1, "endTime": 2, "statusCode": 201}}]}))),
        "ext.dart.io.getHttpProfileRequest" => Some(Ok(json!({"id": "1", "method": "POST", "uri": "http://a/b", "startTime": 1, "endTime": 1,
            "request": {"headers": {"content-type": ["application/json"]}}, "response": {"startTime": 1, "endTime": 2, "statusCode": 201, "headers": {}},
            "requestBody": br#"{"a":1}"#.to_vec()}))),
        _ => Some(Ok(json!({"type": "Success"}))),
    });
    let _ = profile;
    wait_until("row", || async { !r.net.view(&r.id).transactions.is_empty() }).await;
    let key = r.net.view(&r.id).transactions[0].key.clone();
    r.net.select(&r.id, Some(key)).await;
    let t = r.net.view(&r.id).selected.unwrap();
    assert!(t.detail_loaded);
    let body = t.request_body.as_ref().unwrap();
    assert_eq!(
        flask::contexts::network::domain::render_body(body, flask::contexts::network::domain::BodyKind::Json).unwrap(),
        "{\n  \"a\": 1\n}"
    );
}

#[tokio::test]
async fn spec_0004_ca_04_a_request_that_never_got_a_response_fails_with_the_error() {
    let (r, profile) = rig().await;
    let mut failing = req("1", 1, Some(2), None);
    failing["request"]["error"] = json!("Failed host lookup");
    *profile.lock().unwrap() = vec![failing];
    wait_until("failed", || async {
        r.net.view(&r.id).transactions.first().is_some_and(|t| t.status == TransactionStatus::Failed)
    })
    .await;
    let v = r.net.view(&r.id);
    assert_eq!(v.transactions[0].error.as_deref(), Some("Failed host lookup"));
    r.net.set_filter(&r.id, NetworkFilter { status_classes: [StatusClass::Failed].into(), ..Default::default() });
    assert_eq!(r.net.view(&r.id).transactions.len(), 1);
}

#[tokio::test]
async fn spec_0004_ca_08_pausing_stops_polling_until_resumed() {
    let (r, _) = rig().await;
    wait_until("polling", || async { r.vm.calls_of(POLL).len() >= 2 }).await;
    r.net.set_recording(&r.id, false);
    tokio::time::sleep(Duration::from_millis(150)).await; // lets a cycle already in flight finish
    let frozen = r.vm.calls_of(POLL).len();
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(r.vm.calls_of(POLL).len(), frozen);
    r.net.set_recording(&r.id, true);
    wait_until("resumed", || async { r.vm.calls_of(POLL).len() > frozen }).await;
}

#[tokio::test]
async fn spec_0004_ca_09_hot_restart_re_enables_profiling_and_keeps_old_transactions() {
    let (r, profile) = rig().await;
    *profile.lock().unwrap() = vec![req("1", 1, Some(2), Some(200))];
    wait_until("row", || async { r.net.view(&r.id).transactions.len() == 1 }).await;
    r.vm.push_event("Isolate", json!({"kind": "IsolateExit", "isolate": isolate("isolates/1", "main")}));
    r.vm.push_event("Isolate", json!({"kind": "IsolateStart", "isolate": isolate("isolates/2", "main")}));
    wait_until("re-enabled", || async {
        r.vm.calls_of("ext.dart.io.httpEnableTimelineLogging").iter().any(|c| c["isolateId"] == "isolates/2")
    })
    .await;
    // The same VM id on the new isolate is another transaction; the old one stays.
    *profile.lock().unwrap() = vec![req("1", 5, Some(6), Some(404))];
    wait_until("two rows", || async { r.net.view(&r.id).transactions.len() == 2 }).await;
    let _ = (&r.bus, &r.sessions);
}

#[tokio::test]
async fn spec_0004_ca_10_unavailable_when_the_extension_is_not_registered() {
    let r = rig_with(&["ext.flutter.debugPaint"], Arc::default()).await;
    wait_until("unavailable", || async { r.net.view(&r.id).availability == NetworkAvailability::Unavailable }).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(r.vm.calls_of(POLL).is_empty());
}

#[tokio::test]
async fn spec_0004_ca_11_polls_never_overlap() {
    let profile = Arc::new(Mutex::new(vec![]));
    let r = rig_with(&["ext.flutter.debugPaint", POLL], profile).await;
    let (active, max, total) =
        (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
    // Each answer is delayed by blocking the fake VM's handler thread briefly while counting overlap.
    let (a, m, t) = (active.clone(), max.clone(), total.clone());
    r.vm.set_custom(move |method, _| {
        if method != POLL {
            return (method == "ext.dart.io.httpEnableTimelineLogging").then(|| Ok(json!({})));
        }
        let now = a.fetch_add(1, Ordering::SeqCst) + 1;
        m.fetch_max(now, Ordering::SeqCst);
        std::thread::sleep(Duration::from_millis(120)); // slower than the 50 ms interval
        a.fetch_sub(1, Ordering::SeqCst);
        t.fetch_add(1, Ordering::SeqCst);
        Some(Ok(json!({"timestamp": 1, "requests": []})))
    });
    wait_until("several polls", || async { total.load(Ordering::SeqCst) >= 3 }).await;
    assert_eq!(max.load(Ordering::SeqCst), 1);
}

// --- SPEC-0027: exportar HAR ---

fn export_dir(tag: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("flask-har-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[tokio::test]
async fn spec_0027_ca_01_exports_the_filtered_transactions_in_start_order_with_their_details() {
    let (r, profile) = rig().await;
    *profile.lock().unwrap() = vec![
        req("3", 300, Some(390), Some(200)),
        req("1", 100, Some(150), Some(200)),
        req("2", 200, Some(260), Some(404)),
    ];
    let detail_calls = Arc::new(AtomicUsize::new(0));
    let (calls, p) = (detail_calls.clone(), profile.clone());
    r.vm.set_custom(move |m, params| match m {
        POLL => Some(Ok(json!({"type": "HttpProfile", "timestamp": 1_000_000, "requests": p.lock().unwrap().clone()}))),
        "ext.dart.io.getHttpProfileRequest" => {
            calls.fetch_add(1, Ordering::SeqCst);
            let id = params["id"].as_str().unwrap().to_string();
            let mut d = p.lock().unwrap().iter().find(|t| t["id"] == id.as_str()).cloned().unwrap();
            d["response"]["headers"] = json!({"content-type": ["application/json"]});
            d["responseBody"] = json!(br#"{"ok":true}"#.to_vec());
            Some(Ok(d))
        }
        _ => Some(Ok(json!({"type": "Success"}))),
    });
    wait_until("three rows", || async { r.net.view(&r.id).transactions.len() == 3 }).await;
    let path = export_dir("ok").join("out.har");
    r.net.export_har(&r.id, path.clone()).await;
    let har: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(har["log"]["version"], "1.2");
    let entries = har["log"]["entries"].as_array().unwrap();
    let statuses: Vec<i64> = entries.iter().map(|e| e["response"]["status"].as_i64().unwrap()).collect();
    assert_eq!(statuses, [200, 404, 200]);
    assert!(entries.iter().all(|e| e["response"]["content"]["text"] == r#"{"ok":true}"#));
    assert_eq!(detail_calls.load(Ordering::SeqCst), 3);
    assert!(matches!(
        r.net.view(&r.id).har_export,
        Some(flask::contexts::network::application::HarExport::Done { count: 3, .. })
    ));
}

#[tokio::test]
async fn spec_0027_ca_05_a_failed_write_leaves_no_partial_file() {
    let (r, profile) = rig().await;
    *profile.lock().unwrap() = vec![req("1", 100, Some(150), Some(200))];
    wait_until("row", || async { r.net.view(&r.id).transactions.len() == 1 }).await;
    let dir = export_dir("fail");
    let path = dir.join("missing-dir").join("out.har");
    r.net.export_har(&r.id, path.clone()).await;
    assert!(matches!(r.net.view(&r.id).har_export, Some(flask::contexts::network::application::HarExport::Failed(_))));
    assert!(!path.exists());
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0, "nothing left behind");
}

fn tx(
    id: &str,
    method: &str,
    dur: i64,
    code: Option<i64>,
    error: Option<&str>,
) -> flask::contexts::network::domain::HttpTransaction {
    use flask::contexts::network::domain::{HttpRecord, HttpTransaction};
    let r = HttpRecord {
        id: id.into(),
        method: method.into(),
        uri: format!("https://api.test/{id}"),
        start_time: 0,
        end_time: Some(dur),
        status_code: code,
        error: error.map(Into::into),
        ..Default::default()
    };
    HttpTransaction::from_record(0, &r, None, false)
}

#[test]
fn spec_0028_ca_02_only_errors_combines_with_the_method_filter() {
    let all = [
        tx("ok", "GET", 10, Some(200), None),
        tx("nf", "GET", 10, Some(404), None),
        tx("se", "POST", 10, Some(500), None),
        tx("fl", "GET", 10, None, Some("boom")),
    ];
    let shown = |f: &NetworkFilter| all.iter().filter(|t| f.matches(t)).map(|t| t.id.as_str()).collect::<Vec<_>>();
    let mut f = NetworkFilter { only_errors: true, ..Default::default() };
    assert_eq!(shown(&f), ["nf", "se", "fl"]);
    f.methods.insert("GET".into());
    assert_eq!(shown(&f), ["nf", "fl"]);
}

#[test]
fn spec_0028_ca_03_only_slow_keeps_transactions_over_one_second() {
    let all = [tx("fast", "GET", 1_000_000, Some(200), None), tx("slow", "GET", 1_500_000, Some(500), None)];
    let f = NetworkFilter { only_slow: true, ..Default::default() };
    assert_eq!(all.iter().filter(|t| f.matches(t)).map(|t| t.id.as_str()).collect::<Vec<_>>(), ["slow"]);
    let both = NetworkFilter { only_slow: true, only_errors: true, ..Default::default() };
    assert!(both.matches(&all[1]) && !both.matches(&all[0]));
}

#[tokio::test]
async fn spec_0028_ca_01_the_view_counts_errors_over_the_whole_capture() {
    let (r, profile) = rig().await;
    profile.lock().unwrap().extend([
        req("1", 1, Some(2), Some(200)),
        req("2", 1, Some(2), Some(404)),
        req("3", 1, Some(2), Some(500)),
    ]);
    wait_until("three", || async { r.net.view(&r.id).summary.total == 3 }).await;
    r.net.set_filter(&r.id, NetworkFilter { only_errors: true, ..Default::default() });
    let v = r.net.view(&r.id);
    assert_eq!((v.summary.errors, v.transactions.len()), (2, 2));
}
