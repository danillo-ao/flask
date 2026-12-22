//! SPEC-0003 e SPEC-0011: debug console, ponta a ponta contra um VM Service falso.
mod support;

use base64::Engine;
use flask::contexts::bridge::public::BridgeEvent;
use flask::contexts::console::application::{ConsoleFilter, ConsoleService, Expansion};
use flask::contexts::console::domain::{EvaluationState, LogLevel, LogSource, StructuredValue};
use flask::contexts::console::infrastructure::{VmConsoleGateway, lookup_in};
use flask::contexts::session::application::{SessionService, SessionStatus, VmChannels};
use flask::contexts::session::infrastructure::VmServiceGatewayImpl;
use flask::shared_kernel::{AtomicFile, EventBus, LocalAppendFile, SessionId};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use support::{FakeVm, wait_until};

struct Rig {
    vm: FakeVm,
    bus: EventBus,
    console: Arc<ConsoleService>,
    id: SessionId,
    bridge_events: Arc<Mutex<Vec<BridgeEvent>>>,
}

async fn rig() -> Rig {
    let (vm, bus) = (FakeVm::start().await, EventBus::default());
    let sessions = SessionService::new(Arc::new(VmServiceGatewayImpl::default()), bus.clone(), Duration::from_secs(5));
    let channels: Arc<dyn VmChannels> = sessions.clone();
    let console = ConsoleService::new(
        Arc::new(VmConsoleGateway::new(lookup_in(channels))),
        Arc::new(AtomicFile),
        Arc::new(LocalAppendFile),
        bus.clone(),
    );
    sessions.start();
    console.start();
    let seen = Arc::new(Mutex::new(vec![]));
    let (mut sub, sink) = (bus.subscribe(), seen.clone());
    tokio::spawn(async move {
        while let Some(e) = sub.next().await {
            if let Some(b) = e.downcast_ref::<BridgeEvent>() {
                sink.lock().unwrap().push(b.clone());
            }
        }
    });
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
    // The collector listens to its five streams right after the connection.
    wait_until("streams", || async { vm.calls_of("streamListen").len() >= 6 }).await;
    Rig { vm, bus, console, id, bridge_events: seen }
}

fn write(text: &str) -> Value {
    json!({"kind": "WriteEvent", "timestamp": 1000, "bytes": base64::engine::general_purpose::STANDARD.encode(text)})
}

impl Rig {
    async fn wait_total(&self, n: usize) {
        wait_until(&format!("{n} entries"), || async { self.console.view(&self.id).total_count >= n }).await;
    }
}

#[tokio::test]
async fn spec_0003_ca_01_print_becomes_a_stdout_info_entry() {
    let r = rig().await;
    r.vm.push_event("Stdout", write("flutter: olá\n"));
    r.wait_total(1).await;
    let e = r.console.view(&r.id).entries[0].clone();
    assert_eq!((e.source, e.level, e.message.as_str()), (LogSource::Stdout, LogLevel::Info, "olá"));
}

#[tokio::test]
async fn spec_0003_ca_02_one_write_with_two_lines_gives_two_consecutive_entries() {
    let r = rig().await;
    r.vm.push_event("Stdout", write("a\nb\n"));
    r.wait_total(2).await;
    let v = r.console.view(&r.id);
    assert_eq!((v.entries[0].message.as_str(), v.entries[1].message.as_str()), ("a", "b"));
    assert_eq!(v.entries[1].sequence, v.entries[0].sequence + 1);
}

#[tokio::test]
async fn spec_0003_ca_03_and_04_logging_entries_carry_logger_and_rounded_level() {
    let r = rig().await;
    let rec = |level: i64, name: &str| {
        json!({"kind": "Logging", "timestamp": 5, "isolate": {"id": "isolates/1", "name": "main"},
            "logRecord": {"level": level, "time": 5, "message": {"kind": "String", "valueAsString": "x"},
                          "loggerName": {"kind": "String", "valueAsString": name}}})
    };
    r.vm.push_event("Logging", rec(1000, "auth"));
    r.vm.push_event("Logging", rec(850, ""));
    r.wait_total(2).await;
    let v = r.console.view(&r.id);
    assert_eq!(
        (v.entries[0].source, v.entries[0].logger_name.as_deref(), v.entries[0].level),
        (LogSource::Logging, Some("auth"), LogLevel::Severe)
    );
    assert_eq!((v.entries[1].level, v.entries[1].logger_name.clone()), (LogLevel::Info, None));
}

#[tokio::test]
async fn spec_0003_ca_05_and_06_flutter_error_has_frames_that_open_the_source() {
    let r = rig().await;
    r.vm.push_event("Extension", json!({"kind": "Extension", "extensionKind": "Flutter.Error", "timestamp": 7,
        "extensionData": {"description": "overflow", "renderedErrorText": "boom\n#0 f (package:sample_app/main.dart:42:7)"}}));
    r.wait_total(1).await;
    let e = r.console.view(&r.id).entries[0].clone();
    assert_eq!((e.source, e.level), (LogSource::FlutterError, LogLevel::Severe));
    let frame = &e.stack_trace[0];
    assert_eq!(frame.location.as_ref().map(|l| (l.line, l.column)), Some((42, Some(7))));
    r.console.open_frame(&r.id, frame);
    wait_until("open requested", || async {
        r.bridge_events
            .lock()
            .unwrap()
            .iter()
            .any(|b| matches!(b, BridgeEvent::SourceLocationRequested { location, .. } if location.line == 42))
    })
    .await;
}

#[tokio::test]
async fn spec_0003_ca_08_level_filter_hides_and_restores_entries_without_touching_the_buffer() {
    let r = rig().await;
    r.vm.push_event("Stdout", write("info line\n"));
    r.vm.push_event("Stderr", write("severe line\n"));
    r.wait_total(2).await;
    r.console.set_filter(&r.id, ConsoleFilter { min_level: LogLevel::Warning, ..Default::default() });
    let v = r.console.view(&r.id);
    assert_eq!((v.entries.len(), v.total_count), (1, 2));
    r.console.set_filter(&r.id, ConsoleFilter::default());
    assert_eq!(r.console.view(&r.id).entries.len(), 2);
}

#[tokio::test]
async fn spec_0003_ca_09_and_10_evaluation_succeeds_or_fails_with_the_compiler_message() {
    let r = rig().await;
    r.vm.set_custom(|m, p| {
        (m == "evaluate").then(|| match p["expression"].as_str() {
            Some("1 + 1") => Ok(json!({"type": "@Instance", "valueAsString": "2"})),
            _ => Ok(json!({"type": "@Error", "message": "undefined name 'naoExiste'"})),
        })
    });
    r.console.evaluate(&r.id, "1 + 1").await;
    r.console.evaluate(&r.id, "naoExiste").await;
    let ev = r.console.evaluations(&r.id);
    assert_eq!((ev[0].state, ev[0].result_text.as_deref()), (EvaluationState::Succeeded, Some("2")));
    assert_eq!(
        (ev[1].state, ev[1].error_text.as_deref()),
        (EvaluationState::Failed, Some("undefined name 'naoExiste'"))
    );
    assert_eq!(r.vm.calls_of("evaluate")[0]["disableBreakpoints"], true);
}

#[tokio::test]
async fn spec_0003_ca_11_blank_expression_makes_no_vm_call() {
    let r = rig().await;
    r.console.evaluate(&r.id, "   ").await;
    assert!(r.console.evaluations(&r.id).is_empty());
    assert!(r.vm.calls_of("evaluate").is_empty() && r.vm.calls_of("getIsolate").len() == 1); // the one of the handshake
}

#[tokio::test]
async fn spec_0003_ca_12_clear_empties_the_buffer_and_new_entries_keep_coming() {
    let r = rig().await;
    r.vm.push_event("Stdout", write("a\n"));
    r.wait_total(1).await;
    r.console.clear(&r.id);
    assert_eq!(r.console.view(&r.id).total_count, 0);
    r.vm.push_event("Stdout", write("b\n"));
    r.wait_total(1).await;
    assert_eq!(r.console.view(&r.id).entries[0].message, "b");
    let _ = &r.bus;
}

#[tokio::test]
async fn spec_0003_unfinished_line_is_flushed_after_a_short_wait() {
    let r = rig().await;
    r.vm.push_event("Stdout", write("sem newline"));
    r.wait_total(1).await;
    assert_eq!(r.console.view(&r.id).entries[0].message, "sem newline");
}

fn all_sources() -> ConsoleFilter {
    ConsoleFilter { sources: LogSource::ALL.into_iter().collect(), ..Default::default() }
}

fn bg_write(text: &str) -> Value {
    let mut w = write(text);
    w["isolate"] = json!({"id": "isolates/2", "name": "bg"});
    w
}

#[tokio::test]
async fn spec_0011_ca_01_print_in_a_secondary_isolate_carries_its_isolate() {
    let r = rig().await;
    r.vm.push_event("Stdout", bg_write("bg\n"));
    r.wait_total(1).await;
    let e = r.console.view(&r.id).entries[0].clone();
    assert_eq!(
        (e.source, e.message.as_str(), e.isolate_id.as_str(), e.isolate.as_str()),
        (LogSource::Stdout, "bg", "isolates/2", "bg")
    );
}

#[tokio::test]
async fn spec_0011_ca_02_and_04_gc_entries_appear_and_flutter_frames_do_not() {
    let r = rig().await;
    r.vm.push_event("Extension", json!({"kind": "Extension", "extensionKind": "Flutter.Frame", "extensionData": {}}));
    r.vm.push_event(
        "GC",
        json!({"kind": "GC", "reason": "scavenge", "isolate": {"id": "isolates/1", "name": "main"},
        "new": {"used": 1048576}, "old": {"used": 0}}),
    );
    r.wait_total(1).await;
    r.console.set_filter(&r.id, all_sources());
    let v = r.console.view(&r.id);
    assert_eq!(v.total_count, 1);
    assert_eq!((v.entries[0].source, v.entries[0].level), (LogSource::Gc, LogLevel::Fine));
    assert!(v.entries[0].message.starts_with("GC (scavenge)"));
}

#[tokio::test]
async fn spec_0011_ca_03_post_event_becomes_an_extension_entry() {
    let r = rig().await;
    r.vm.push_event(
        "Extension",
        json!({"kind": "Extension", "extensionKind": "my_app.login", "extensionData": {"user": "a"}}),
    );
    r.wait_total(1).await;
    r.console.set_filter(&r.id, all_sources());
    let e = r.console.view(&r.id).entries[0].clone();
    assert_eq!((e.source, e.message.as_str()), (LogSource::Extension, "my_app.login"));
    let user = ("user".to_string(), StructuredValue::Text("a".into()));
    assert_eq!(e.details, Some(StructuredValue::Fields(vec![user])));
}

fn logging_with_error() -> Value {
    json!({"kind": "Logging", "isolate": {"id": "isolates/1", "name": "main"}, "logRecord": {
        "level": 800, "time": 5, "sequenceNumber": 1,
        "message": {"kind": "String", "valueAsString": "x"},
        "error": {"kind": "PlainInstance", "id": "objects/9", "class": {"name": "StateError"}}}})
}

fn error_object(e: &flask::contexts::console::domain::LogEntry) -> String {
    let Some(StructuredValue::Fields(f)) = &e.details else { panic!("no details") };
    match f.iter().find(|(n, _)| n == "error") {
        Some((_, StructuredValue::Object { id, .. })) => id.clone(),
        other => panic!("error is not an object: {other:?}"),
    }
}

#[tokio::test]
async fn spec_0011_ca_05_expanding_error_calls_get_object_and_shows_its_message() {
    let r = rig().await;
    r.vm.set_custom(|m, p| {
        (m == "getObject" && p["objectId"] == "objects/9").then(|| {
            Ok(json!({"type": "Instance", "kind": "PlainInstance", "fields": [
                {"decl": {"name": "message"}, "value": {"kind": "String", "valueAsString": "boom"}}]}))
        })
    });
    r.vm.push_event("Logging", logging_with_error());
    r.wait_total(1).await;
    let e = r.console.view(&r.id).entries[0].clone();
    let obj = error_object(&e);
    r.console.expand_object(&r.id, &e.isolate_id, &obj).await;
    assert_eq!(r.vm.calls_of("getObject").last().unwrap()["isolateId"], "isolates/1");
    assert_eq!(
        r.console.expansion(&r.id, &e.isolate_id, &obj),
        Some(Expansion::Loaded(vec![("message".into(), StructuredValue::Text("boom".into()))]))
    );
}

#[tokio::test]
async fn spec_0011_ca_06_collected_object_is_unavailable_without_error() {
    let r = rig().await;
    r.vm.set_custom(|m, _| (m == "getObject").then(|| Ok(json!({"type": "Sentinel", "kind": "Collected"}))));
    r.vm.push_event("Logging", logging_with_error());
    r.wait_total(1).await;
    let e = r.console.view(&r.id).entries[0].clone();
    let obj = error_object(&e);
    r.console.expand_object(&r.id, &e.isolate_id, &obj).await;
    assert_eq!(r.console.expansion(&r.id, &e.isolate_id, &obj), Some(Expansion::Unavailable));
}

#[tokio::test]
async fn spec_0011_ca_07_isolate_filter_hides_other_isolates_until_cleared() {
    let r = rig().await;
    r.vm.push_event("Stdout", write("main line\n"));
    r.vm.push_event("Stdout", bg_write("bg line\n"));
    r.wait_total(2).await;
    let main_only = ConsoleFilter { isolates: ["isolates/1".to_string()].into(), ..Default::default() };
    r.console.set_filter(&r.id, main_only);
    let v = r.console.view(&r.id);
    assert_eq!((v.entries.len(), v.entries[0].message.as_str()), (1, "main line"));
    assert_eq!(v.isolates.len(), 2);
    r.console.set_filter(&r.id, ConsoleFilter::default());
    assert_eq!(r.console.view(&r.id).entries.len(), 2);
}

#[tokio::test]
async fn spec_0011_ca_08_logger_filter_keeps_only_that_loggers_entries() {
    let r = rig().await;
    let rec = |name: &str| {
        json!({"kind": "Logging", "logRecord": {"level": 800, "time": 5,
            "message": {"kind": "String", "valueAsString": name},
            "loggerName": {"kind": "String", "valueAsString": name}}})
    };
    r.vm.push_event("Logging", rec("auth"));
    r.vm.push_event("Logging", rec("db"));
    r.vm.push_event("Stdout", write("plain\n"));
    r.wait_total(3).await;
    assert_eq!(r.console.view(&r.id).loggers, ["auth", "db"]);
    r.console.set_filter(&r.id, ConsoleFilter { loggers: ["auth".to_string()].into(), ..Default::default() });
    let v = r.console.view(&r.id);
    assert_eq!(v.entries.len(), 1);
    assert_eq!((v.entries[0].source, v.entries[0].logger_name.as_deref()), (LogSource::Logging, Some("auth")));
}

#[tokio::test]
async fn spec_0011_ca_09_entries_of_an_exited_isolate_stay_in_the_buffer() {
    let r = rig().await;
    r.vm.push_event("Isolate", json!({"kind": "IsolateStart", "isolate": {"id": "isolates/2", "name": "bg"}}));
    r.vm.push_event("Stdout", bg_write("bg\n"));
    r.wait_total(1).await;
    r.vm.push_event("Isolate", json!({"kind": "IsolateExit", "isolate": {"id": "isolates/2", "name": "bg"}}));
    wait_until("exit seen", || async { r.console.view(&r.id).exited_isolates.contains("isolates/2") }).await;
    let v = r.console.view(&r.id);
    assert_eq!((v.total_count, v.entries[0].isolate.as_str()), (1, "bg"));
}

#[tokio::test]
async fn spec_0011_ca_10_gc_and_extension_sources_start_off() {
    let f = ConsoleFilter::default();
    assert!(!f.sources.contains(&LogSource::Gc) && !f.sources.contains(&LogSource::Extension));
    assert!(f.sources.contains(&LogSource::Stdout));
}
