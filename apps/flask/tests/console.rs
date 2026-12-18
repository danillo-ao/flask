//! SPEC-0003: debug console, ponta a ponta contra um VM Service falso.
mod support;

use base64::Engine;
use flask::contexts::bridge::public::BridgeEvent;
use flask::contexts::console::application::{ConsoleFilter, ConsoleService};
use flask::contexts::console::domain::{EvaluationState, LogLevel, LogSource};
use flask::contexts::console::infrastructure::{VmConsoleGateway, lookup_in};
use flask::contexts::session::application::{SessionService, SessionStatus, VmChannels};
use flask::contexts::session::infrastructure::VmServiceGatewayImpl;
use flask::shared_kernel::{EventBus, SessionId};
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
    let console = ConsoleService::new(Arc::new(VmConsoleGateway::new(lookup_in(channels))), bus.clone());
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
    bus.publish(BridgeEvent::SessionStarted { session_id: id.clone(), name: "a".into(), workspace_folder: None });
    bus.publish(BridgeEvent::VmServiceUriReceived { session_id: id.clone(), uri: vm.uri.clone() });
    wait_until("connected", || async {
        sessions.current().sessions.first().is_some_and(|s| s.status == SessionStatus::Connected)
    })
    .await;
    // The collector listens to its four streams right after the connection.
    wait_until("streams", || async { vm.calls_of("streamListen").len() >= 5 }).await;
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
