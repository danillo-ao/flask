//! Adaptador do debug console sobre o VM Service (SPEC-0003 seção 7).
use super::application::{ConsoleGateway, EvaluationOutcome};
use super::domain::{LogLevel, LogRecord, LogSource, parse_stack_trace};
use crate::contexts::session::public::{StreamEvent, VmCallError, VmChannel, VmChannels};
use crate::shared_kernel::{SessionId, now_ms};
use async_trait::async_trait;
use base64::Engine;
use serde_json::{Map, Value, json};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{broadcast, mpsc};
use tokio::time::Instant;

const MAX_STRING_LENGTH: u64 = 64 * 1024;
const TAIL_FLUSH_DELAY: Duration = Duration::from_millis(200);
pub const EVALUATION_TIMEOUT: Duration = Duration::from_secs(5);

/// Flutter on Apple platforms prefixes every `print` line with this.
const APPLE_PRINT_PREFIX: &str = "flutter: ";

fn time_of(ms: Option<&Value>) -> i64 {
    ms.and_then(Value::as_i64).unwrap_or_else(now_ms)
}

fn isolate_name(event: &Value) -> Option<String> {
    event["isolate"]["name"].as_str().filter(|n| !n.is_empty()).map(str::to_string)
}

fn isolate_id_of(event: &Value) -> Option<&str> {
    event["isolate"]["id"].as_str()
}

/// An `InstanceRef` the VM truncated: needs a `getObject` to complete.
fn is_truncated_string(r: &Value) -> bool {
    r["valueAsStringIsTruncated"] == true
}

/// String content of an `InstanceRef`; `None` for Null instances or non-strings.
fn string_of(r: &Value) -> Option<String> {
    if !r.is_object() || r["kind"] == "Null" {
        return None;
    }
    r["valueAsString"].as_str().map(str::to_string)
}

/// Turns the `WriteEvent`s of one stream (`Stdout` or `Stderr`) into one
/// record per line (SPEC-0003 section 7). The VM may send a line and its
/// newline in separate events, so the unfinished tail waits for the rest.
// shortcut: a multi-byte character split across two events decodes as
// U+FFFD; chunked decoding is the fix if a tool ever hits it.
pub struct WriteLineAssembler {
    source: LogSource,
    tail: String,
    tail_time: i64,
    tail_isolate: String,
}

impl WriteLineAssembler {
    pub fn new(source: LogSource) -> Self {
        Self { source, tail: String::new(), tail_time: 0, tail_isolate: String::new() }
    }

    pub fn has_tail(&self) -> bool {
        !self.tail.is_empty()
    }

    pub fn add(&mut self, event: &Value, main_isolate: &str) -> Vec<LogRecord> {
        let Some(bytes) = event["bytes"].as_str() else { return vec![] };
        let decoded = base64::engine::general_purpose::STANDARD.decode(bytes).unwrap_or_default();
        let text = String::from_utf8_lossy(&decoded);
        let time = time_of(event.get("timestamp"));
        let isolate = isolate_name(event).unwrap_or_else(|| main_isolate.to_string());
        let joined = format!("{}{text}", self.tail);
        let mut lines: Vec<&str> = joined.split('\n').collect();
        let tail = lines.pop().unwrap_or_default().to_string(); // '' when the text ended with a newline
        let first_time = if self.tail.is_empty() { time } else { self.tail_time };
        let records: Vec<LogRecord> = lines
            .iter()
            .enumerate()
            .map(|(i, line)| self.record(line, if i == 0 { first_time } else { time }, &isolate))
            .collect();
        if (!tail.is_empty() && self.tail.is_empty()) || !lines.is_empty() {
            self.tail_time = time;
            self.tail_isolate = isolate;
        }
        self.tail = tail;
        records
    }

    /// The unfinished line, for when no newline arrives in time.
    pub fn flush_tail(&mut self) -> Option<LogRecord> {
        if self.tail.is_empty() {
            return None;
        }
        let tail = std::mem::take(&mut self.tail);
        Some(self.record(&tail, self.tail_time, &self.tail_isolate.clone()))
    }

    fn record(&self, line: &str, time: i64, isolate: &str) -> LogRecord {
        let message = match line.strip_prefix(APPLE_PRINT_PREFIX) {
            Some(rest) if self.source == LogSource::Stdout => rest,
            _ => line,
        };
        LogRecord {
            timestamp: time,
            isolate: isolate.to_string(),
            source: self.source,
            level: if self.source == LogSource::Stderr { LogLevel::Severe } else { LogLevel::Info },
            logger_name: None,
            message: message.to_string(),
            error: None,
            stack_trace: vec![],
        }
    }
}

/// `Extension` event of kind `Flutter.Error`; other kinds yield `None`.
pub fn parse_flutter_error(event: &Value, main_isolate: &str) -> Option<LogRecord> {
    if event["extensionKind"] != "Flutter.Error" {
        return None;
    }
    let data = event["extensionData"].as_object()?;
    let rendered = data.get("renderedErrorText").and_then(Value::as_str);
    Some(LogRecord {
        timestamp: time_of(event.get("timestamp")),
        isolate: isolate_name(event).unwrap_or_else(|| main_isolate.to_string()),
        source: LogSource::FlutterError,
        level: LogLevel::Severe,
        logger_name: None,
        message: data
            .get("description")
            .map(|d| d.as_str().map_or_else(|| d.to_string(), str::to_string))
            .unwrap_or_default(),
        error: rendered.map(str::to_string),
        stack_trace: rendered.map(parse_stack_trace).unwrap_or_default(),
    })
}

/// Builds the record of a `Logging` event from the already completed strings.
pub fn log_record_of(
    event: &Value,
    main_isolate: &str,
    message: Option<String>,
    logger_name: Option<String>,
    error: Option<String>,
    stack_trace: Option<String>,
) -> LogRecord {
    let rec = &event["logRecord"];
    let level = rec["level"].as_i64().unwrap_or_else(|| LogLevel::Info.value());
    LogRecord {
        timestamp: time_of(rec.get("time").or_else(|| event.get("timestamp"))),
        isolate: isolate_name(event).unwrap_or_else(|| main_isolate.to_string()),
        source: LogSource::Logging,
        level: LogLevel::from_value(level),
        logger_name: logger_name.filter(|n| !n.is_empty()),
        message: message.unwrap_or_default(),
        error,
        stack_trace: stack_trace.map(|t| parse_stack_trace(&t)).unwrap_or_default(),
    }
}

pub type ChannelLookup = Arc<dyn Fn(&SessionId) -> Option<Arc<dyn VmChannel>> + Send + Sync>;

/// Convenience for bootstrap: look channels up in Session.
pub fn lookup_in(channels: Arc<dyn VmChannels>) -> ChannelLookup {
    Arc::new(move |id| channels.channel_of(id))
}

pub struct VmConsoleGateway {
    channel_of: ChannelLookup,
}

impl VmConsoleGateway {
    pub fn new(channel_of: ChannelLookup) -> Self {
        Self { channel_of }
    }
}

const STREAMS: [&str; 4] = ["Stdout", "Stderr", "Logging", "Extension"];

async fn full_text(channel: &dyn VmChannel, isolate_id: Option<&str>, r: &Value) -> Option<String> {
    let Some(isolate_id) = isolate_id.filter(|_| is_truncated_string(r)) else { return string_of(r) };
    let mut params = Map::new();
    params.insert("isolateId".into(), json!(isolate_id));
    params.insert("objectId".into(), r["id"].clone());
    params.insert("offset".into(), json!(0));
    params.insert("count".into(), json!(MAX_STRING_LENGTH));
    match channel.call("getObject", params).await {
        Ok(full) => string_of(&full).or_else(|| string_of(r)),
        Err(_) => string_of(r), // the object was collected: keep the prefix
    }
}

async fn logging_record(channel: &dyn VmChannel, event: &Value, main: &str) -> Option<LogRecord> {
    let rec = event["logRecord"].as_object()?;
    let iso = isolate_id_of(event);
    let null = Value::Null;
    let get = |k: &str| rec.get(k).unwrap_or(&null);
    Some(log_record_of(
        event,
        main,
        full_text(channel, iso, get("message")).await,
        full_text(channel, iso, get("loggerName")).await,
        full_text(channel, iso, get("error")).await,
        full_text(channel, iso, get("stackTrace")).await,
    ))
}

async fn run_collect(
    channel: Arc<dyn VmChannel>,
    main_name: Arc<dyn Fn() -> String + Send + Sync>,
    tx: mpsc::UnboundedSender<LogRecord>,
) {
    let mut events = channel.events(); // subscribe before listening: no event is missed
    for s in STREAMS {
        let _ = channel.listen_stream(s).await; // a stream the VM refuses is just silent
    }
    let mut writers = [WriteLineAssembler::new(LogSource::Stdout), WriteLineAssembler::new(LogSource::Stderr)];
    let mut deadlines: [Option<Instant>; 2] = [None, None];
    loop {
        let next = deadlines.iter().flatten().min().copied();
        tokio::select! {
            ev = events.recv() => {
                let StreamEvent { stream, event } = match ev {
                    Ok(e) => e,
                    Err(broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(broadcast::error::RecvError::Closed) => break,
                };
                let main = main_name();
                let records = match stream.as_str() {
                    s @ ("Stdout" | "Stderr") => {
                        let i = usize::from(s == "Stderr");
                        let out = writers[i].add(&event, &main);
                        deadlines[i] = writers[i].has_tail().then(|| Instant::now() + TAIL_FLUSH_DELAY);
                        out
                    }
                    "Logging" => logging_record(channel.as_ref(), &event, &main).await.into_iter().collect(),
                    "Extension" => parse_flutter_error(&event, &main).into_iter().collect(),
                    _ => vec![],
                };
                if records.into_iter().any(|r| tx.send(r).is_err()) {
                    return;
                }
            }
            () = async { tokio::time::sleep_until(next.expect("guarded")).await }, if next.is_some() => {
                let now = Instant::now();
                for i in 0..2 {
                    if deadlines[i].is_some_and(|d| d <= now) {
                        deadlines[i] = None;
                        if let Some(r) = writers[i].flush_tail() {
                            let _ = tx.send(r);
                        }
                    }
                }
            }
            () = tx.closed() => return,
        }
    }
    for w in &mut writers {
        if let Some(r) = w.flush_tail() {
            let _ = tx.send(r);
        }
    }
}

#[async_trait]
impl ConsoleGateway for VmConsoleGateway {
    fn collect(
        &self,
        id: &SessionId,
        main_isolate_name: Arc<dyn Fn() -> String + Send + Sync>,
    ) -> mpsc::UnboundedReceiver<LogRecord> {
        let (tx, rx) = mpsc::unbounded_channel();
        if let Some(channel) = (self.channel_of)(id) {
            tokio::spawn(run_collect(channel, main_isolate_name, tx));
        }
        rx
    }

    async fn evaluate(&self, id: &SessionId, isolate_id: &str, expression: &str) -> EvaluationOutcome {
        use EvaluationOutcome::Failed;
        let Some(channel) = (self.channel_of)(id) else { return Failed("Sessão desconectada.".into()) };
        let run = async {
            let isolate = channel.call("getIsolate", obj(json!({"isolateId": isolate_id}))).await?;
            let Some(root_lib) = isolate["rootLib"]["id"].as_str() else {
                return Ok(Failed("Biblioteca raiz não encontrada.".into()));
            };
            let r = channel
                .call(
                    "evaluate",
                    obj(json!({
                        "isolateId": isolate_id,
                        "targetId": root_lib,
                        "expression": expression,
                        "disableBreakpoints": true,
                    })),
                )
                .await?;
            Ok::<_, VmCallError>(outcome_of(&r))
        };
        match tokio::time::timeout(EVALUATION_TIMEOUT, run).await {
            Err(_) => Failed(format!("Tempo esgotado ({} s).", EVALUATION_TIMEOUT.as_secs())),
            Ok(Ok(outcome)) => outcome,
            Ok(Err(VmCallError::Rpc { message, details, .. })) => Failed(details.unwrap_or(message)),
            Ok(Err(e)) => Failed(e.to_string()),
        }
    }
}

fn obj(v: Value) -> Map<String, Value> {
    v.as_object().cloned().unwrap_or_default()
}

fn outcome_of(r: &Value) -> EvaluationOutcome {
    if matches!(r["type"].as_str(), Some("@Error" | "Error")) {
        return EvaluationOutcome::Failed(r["message"].as_str().unwrap_or("Erro de avaliação.").to_string());
    }
    if let Some(v) = r["valueAsString"].as_str() {
        return EvaluationOutcome::Succeeded(v.to_string());
    }
    let cls = r["class"]["name"].as_str().unwrap_or("?");
    EvaluationOutcome::Succeeded(format!("{cls} ({})", r["id"].as_str().unwrap_or("")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(text: &str, t: i64) -> Value {
        json!({"bytes": base64::engine::general_purpose::STANDARD.encode(text), "timestamp": t})
    }

    #[test]
    fn writes_become_one_record_per_line_and_strip_the_apple_prefix() {
        let mut a = WriteLineAssembler::new(LogSource::Stdout);
        let r = a.add(&write("flutter: oi\nsegunda", 1), "main");
        assert_eq!(r.len(), 1);
        assert_eq!((r[0].message.as_str(), r[0].level), ("oi", LogLevel::Info));
        assert!(a.has_tail());
        let r = a.add(&write(" linha\n", 2), "main");
        assert_eq!((r[0].message.as_str(), r[0].timestamp), ("segunda linha", 1));
        assert!(!a.has_tail() && a.flush_tail().is_none());
    }

    #[test]
    fn stderr_is_severe_and_tail_can_be_flushed() {
        let mut a = WriteLineAssembler::new(LogSource::Stderr);
        assert!(a.add(&write("sem newline", 1), "main").is_empty());
        let r = a.flush_tail().unwrap();
        assert_eq!((r.message.as_str(), r.level, r.source), ("sem newline", LogLevel::Severe, LogSource::Stderr));
    }

    #[test]
    fn flutter_error_carries_rendered_text_and_frames() {
        let ev = json!({"extensionKind": "Flutter.Error", "timestamp": 5, "extensionData": {
            "description": "boom", "renderedErrorText": "oops\n#0 f (package:a/b.dart:3:4)"}});
        let r = parse_flutter_error(&ev, "main").unwrap();
        assert_eq!((r.message.as_str(), r.stack_trace.len()), ("boom", 1));
        assert!(parse_flutter_error(&json!({"extensionKind": "Other"}), "main").is_none());
    }

    #[test]
    fn logging_level_rounds_down_and_empty_logger_is_dropped() {
        let ev = json!({"logRecord": {"level": 850, "time": 9}});
        let r = log_record_of(&ev, "main", Some("m".into()), Some(String::new()), None, None);
        assert_eq!((r.level, r.timestamp, r.logger_name), (LogLevel::Info, 9, None));
    }

    #[test]
    fn evaluation_outcomes() {
        assert!(
            matches!(outcome_of(&json!({"type": "@Error", "message": "x"})), EvaluationOutcome::Failed(m) if m == "x")
        );
        assert!(matches!(outcome_of(&json!({"valueAsString": "2"})), EvaluationOutcome::Succeeded(v) if v == "2"));
        assert!(
            matches!(outcome_of(&json!({"class": {"name": "Foo"}, "id": "o/1"})), EvaluationOutcome::Succeeded(v) if v == "Foo (o/1)")
        );
    }
}
