//! SPEC-0029 (exportar logs e gravá-los em disco) e SPEC-0030 (contagens), com um coletor falso e arquivos reais.
mod support;

use async_trait::async_trait;
use flask::contexts::console::application::{
    ConsoleFilter, ConsoleGateway, ConsoleService, EvaluationOutcome, LogExport, MainIsolate,
};
use flask::contexts::console::domain::{LogFileState, LogLevel, LogRecord, LogSource, StructuredValue};
use flask::contexts::session::public::{BuildMode, SessionEvent};
use flask::shared_kernel::{AppendFile, AtomicFile, EventBus, IsolateRef, LocalAppendFile, SessionId};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use support::wait_until;
use tokio::sync::mpsc;

#[derive(Default)]
struct FakeCollector(Mutex<Option<mpsc::UnboundedSender<LogRecord>>>);

#[async_trait]
impl ConsoleGateway for FakeCollector {
    fn collect(&self, _: &SessionId, _: MainIsolate) -> mpsc::UnboundedReceiver<LogRecord> {
        let (tx, rx) = mpsc::unbounded_channel();
        *self.0.lock().unwrap() = Some(tx);
        rx
    }
    async fn expand_object(&self, _: &SessionId, _: &str, _: &str) -> Option<Vec<(String, StructuredValue)>> {
        None
    }
    async fn evaluate(&self, _: &SessionId, _: &str, _: &str) -> EvaluationOutcome {
        EvaluationOutcome::Failed(String::new())
    }
}

/// Accepts `room` bytes, then every write fails.
struct FullDisk(usize);

impl AppendFile for FullDisk {
    fn open(&self, _: &Path) -> Result<Box<dyn Write + Send>, String> {
        struct W(usize);
        impl Write for W {
            fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
                if self.0 < b.len() {
                    return Err(std::io::Error::other("disco cheio"));
                }
                self.0 -= b.len();
                Ok(b.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        Ok(Box::new(W(self.0)))
    }
}

struct Rig {
    bus: EventBus,
    console: Arc<ConsoleService>,
    collector: Arc<FakeCollector>,
    id: SessionId,
}

fn record(level: LogLevel, message: &str) -> LogRecord {
    LogRecord {
        timestamp: 1_000,
        isolate_id: "isolates/1".into(),
        isolate: "main".into(),
        source: LogSource::Stdout,
        level,
        logger_name: None,
        message: message.into(),
        error: None,
        stack_trace: vec![],
        details: None,
    }
}

impl Rig {
    fn push(&self, level: LogLevel, message: &str) {
        self.collector.0.lock().unwrap().as_ref().unwrap().send(record(level, message)).unwrap();
    }
}

async fn rig_with(append: Arc<dyn AppendFile>) -> Rig {
    let (bus, collector) = (EventBus::default(), Arc::new(FakeCollector::default()));
    let console = ConsoleService::new(collector.clone(), Arc::new(AtomicFile), append, bus.clone());
    console.start();
    let id = SessionId("s".into());
    let main_isolate = IsolateRef { id: "isolates/1".into(), name: "main".into() };
    bus.publish(SessionEvent::Connected { session_id: id.clone(), build_mode: BuildMode::Debug, main_isolate });
    wait_until("collecting", || async { collector.0.lock().unwrap().is_some() }).await;
    Rig { bus, console, collector, id }
}

fn temp_dir(tag: &str) -> PathBuf {
    static SEQ: AtomicU32 = AtomicU32::new(0);
    let n = SEQ.fetch_add(1, Ordering::Relaxed);
    let d = std::env::temp_dir().join(format!("flask-logs-{tag}-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn lines(path: &Path) -> Vec<String> {
    std::fs::read_to_string(path).unwrap_or_default().lines().map(String::from).collect()
}

#[cfg(unix)]
fn mode(path: &Path) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path).unwrap().permissions().mode() & 0o777
}

#[tokio::test]
async fn spec_0029_ca_04_export_writes_only_the_visible_entries() {
    let r = rig_with(Arc::new(LocalAppendFile)).await;
    r.push(LogLevel::Info, "um");
    r.push(LogLevel::Warning, "dois");
    r.push(LogLevel::Fine, "três");
    wait_until("three", || async { r.console.view(&r.id).total_count == 3 }).await;
    r.console.set_filter(&r.id, ConsoleFilter { min_level: LogLevel::Info, ..Default::default() });
    let (dir, json) = (temp_dir("export"), temp_dir("export-json"));
    r.console.export(&r.id, dir.join("a.log")).await;
    let got = lines(&dir.join("a.log"));
    assert_eq!(got.len(), 2);
    assert!(got[0].ends_with("INFO [stdout] um") && got[1].ends_with("WARNING [stdout] dois"), "{got:?}");
    assert_eq!(r.console.view(&r.id).export, Some(LogExport::Done { path: dir.join("a.log"), count: 2 }));
    r.console.export(&r.id, json.join("a.jsonl")).await;
    let first: serde_json::Value = serde_json::from_str(&lines(&json.join("a.jsonl"))[0]).unwrap();
    assert_eq!(first["message"], "um");
}

#[tokio::test]
async fn spec_0029_ca_05_the_file_keeps_entries_beyond_the_console_limit() {
    let r = rig_with(Arc::new(LocalAppendFile)).await;
    let path = temp_dir("sink").join("s.log");
    r.console.start_log_file(&r.id, path.clone());
    for i in 0..25_000 {
        r.push(LogLevel::Info, &format!("linha {i}"));
    }
    wait_until("written", || async { r.console.view(&r.id).log_file.is_some_and(|s| s.written_count() == 25_000) })
        .await;
    let v = r.console.view(&r.id);
    assert_eq!(v.total_count, 20_000);
    let got = lines(&path);
    assert_eq!(got.len(), 25_000);
    assert!(got[0].ends_with("linha 0") && got[24_999].ends_with("linha 24999"));
}

#[tokio::test]
async fn spec_0029_ca_06_a_write_error_stops_the_sink_and_the_console_goes_on() {
    let r = rig_with(Arc::new(FullDisk(10))).await;
    r.console.start_log_file(&r.id, "/tmp/ignored.log".into());
    r.push(LogLevel::Info, "não cabe no disco");
    wait_until("failed", || async {
        r.console.view(&r.id).log_file.is_some_and(|s| *s.state() == LogFileState::Failed("disco cheio".into()))
    })
    .await;
    r.push(LogLevel::Info, "depois");
    wait_until("still collecting", || async { r.console.view(&r.id).total_count == 2 }).await;
    assert_eq!(r.console.view(&r.id).log_file.unwrap().written_count(), 0);
}

#[tokio::test]
async fn spec_0029_ca_07_session_disconnected_closes_the_sink() {
    let r = rig_with(Arc::new(LocalAppendFile)).await;
    let path = temp_dir("closed").join("s.log");
    r.console.start_log_file(&r.id, path.clone());
    r.push(LogLevel::Info, "antes");
    wait_until("one", || async { r.console.view(&r.id).log_file.is_some_and(|s| s.written_count() == 1) }).await;
    r.bus.publish(SessionEvent::Disconnected { session_id: r.id.clone() });
    wait_until("closed", || async {
        r.console.view(&r.id).log_file.is_some_and(|s| *s.state() == LogFileState::Closed)
    })
    .await;
    assert_eq!(r.console.view(&r.id).log_file.unwrap().written_count(), 1);
    // A late record never reaches the file (the collector may already be gone).
    let late = r.collector.0.lock().unwrap().clone().unwrap();
    let _ = late.send(LogRecord { message: "depois".into(), ..record(LogLevel::Info, "") });
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    let got = lines(&path);
    assert_eq!(got.len(), 1);
    assert!(got[0].ends_with("antes"));
}

#[tokio::test]
async fn spec_0029_ca_08_a_failed_export_leaves_no_file() {
    let r = rig_with(Arc::new(LocalAppendFile)).await;
    r.push(LogLevel::Info, "um");
    wait_until("one", || async { r.console.view(&r.id).total_count == 1 }).await;
    let dir = temp_dir("missing");
    let target = dir.join("nao-existe").join("a.log");
    r.console.export(&r.id, target.clone()).await;
    assert!(matches!(r.console.view(&r.id).export, Some(LogExport::Failed(_))));
    assert!(!target.exists());
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
}

#[cfg(unix)]
#[tokio::test]
async fn spec_0029_ca_09_files_are_created_readable_by_the_user_only() {
    let r = rig_with(Arc::new(LocalAppendFile)).await;
    r.push(LogLevel::Info, "um");
    wait_until("one", || async { r.console.view(&r.id).total_count == 1 }).await;
    let dir = temp_dir("mode");
    r.console.export(&r.id, dir.join("e.log")).await;
    r.console.start_log_file(&r.id, dir.join("s.log"));
    assert_eq!((mode(&dir.join("e.log")), mode(&dir.join("s.log"))), (0o600, 0o600));
}

#[tokio::test]
async fn spec_0030_ca_05_the_view_counts_each_logger_and_band() {
    let r = rig_with(Arc::new(LocalAppendFile)).await;
    let tx = r.collector.0.lock().unwrap().clone().unwrap();
    for _ in 0..3 {
        tx.send(LogRecord { logger_name: Some("http".into()), ..record(LogLevel::Severe, "x") }).unwrap();
    }
    wait_until("three", || async { r.console.view(&r.id).total_count == 3 }).await;
    let v = r.console.view(&r.id);
    assert_eq!(v.logger_counts.get("http"), Some(&3));
    assert!(v.band_counts.contains(&(flask::contexts::console::domain::LevelBand::Severe, 3)));
}
