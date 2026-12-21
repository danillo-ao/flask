//! Adaptador do debug console sobre o VM Service (SPEC-0003 e SPEC-0011 seção 7).
use super::application::{ConsoleGateway, EvaluationOutcome, MainIsolate};
use super::domain::{LogLevel, LogRecord, LogSource, StructuredValue, gc_message, is_log_extension, parse_stack_trace};
use crate::contexts::session::public::{StreamEvent, VmCallError, VmChannel, VmChannels};
use crate::shared_kernel::{IsolateRef, SessionId, now_ms};
use async_trait::async_trait;
use base64::Engine;
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{broadcast, mpsc};
use tokio::time::Instant;

const MAX_STRING_LENGTH: u64 = 64 * 1024;
const TAIL_FLUSH_DELAY: Duration = Duration::from_millis(200);
pub const EVALUATION_TIMEOUT: Duration = Duration::from_secs(5);
pub const EXPANSION_TIMEOUT: Duration = Duration::from_secs(5);

/// Flutter on Apple platforms prefixes every `print` line with this.
const APPLE_PRINT_PREFIX: &str = "flutter: ";

fn time_of(ms: Option<&Value>) -> i64 {
    ms.and_then(Value::as_i64).unwrap_or_else(now_ms)
}

/// The event's isolate; events that name none belong to the main isolate.
fn isolate_of(event: &Value, main: &IsolateRef) -> IsolateRef {
    match event["isolate"]["id"].as_str() {
        Some(id) if !id.is_empty() => IsolateRef {
            id: id.to_string(),
            name: event["isolate"]["name"].as_str().filter(|n| !n.is_empty()).unwrap_or(id).to_string(),
        },
        _ => main.clone(),
    }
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
    tail_isolate: IsolateRef,
}

impl WriteLineAssembler {
    pub fn new(source: LogSource) -> Self {
        Self {
            source,
            tail: String::new(),
            tail_time: 0,
            tail_isolate: IsolateRef { id: String::new(), name: String::new() },
        }
    }

    pub fn has_tail(&self) -> bool {
        !self.tail.is_empty()
    }

    pub fn add(&mut self, event: &Value, main_isolate: &IsolateRef) -> Vec<LogRecord> {
        let Some(bytes) = event["bytes"].as_str() else { return vec![] };
        let decoded = base64::engine::general_purpose::STANDARD.decode(bytes).unwrap_or_default();
        let text = String::from_utf8_lossy(&decoded);
        let time = time_of(event.get("timestamp"));
        let isolate = isolate_of(event, main_isolate);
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

    fn record(&self, line: &str, time: i64, isolate: &IsolateRef) -> LogRecord {
        let message = match line.strip_prefix(APPLE_PRINT_PREFIX) {
            Some(rest) if self.source == LogSource::Stdout => rest,
            _ => line,
        };
        LogRecord {
            timestamp: time,
            isolate_id: isolate.id.clone(),
            isolate: isolate.name.clone(),
            source: self.source,
            level: if self.source == LogSource::Stderr { LogLevel::Severe } else { LogLevel::Info },
            logger_name: None,
            message: message.to_string(),
            error: None,
            stack_trace: vec![],
            details: None,
        }
    }
}

/// `Extension` event of kind `Flutter.Error`; other kinds yield `None`.
pub fn parse_flutter_error(event: &Value, main_isolate: &IsolateRef) -> Option<LogRecord> {
    if event["extensionKind"] != "Flutter.Error" {
        return None;
    }
    let data = event["extensionData"].as_object()?;
    let rendered = data.get("renderedErrorText").and_then(Value::as_str);
    let isolate = isolate_of(event, main_isolate);
    Some(LogRecord {
        timestamp: time_of(event.get("timestamp")),
        isolate_id: isolate.id,
        isolate: isolate.name,
        source: LogSource::FlutterError,
        level: LogLevel::Severe,
        logger_name: None,
        message: data
            .get("description")
            .map(|d| d.as_str().map_or_else(|| d.to_string(), str::to_string))
            .unwrap_or_default(),
        error: rendered.map(str::to_string),
        stack_trace: rendered.map(parse_stack_trace).unwrap_or_default(),
        details: None,
    })
}

/// Plain JSON as structured fields; arrays are numbered from 0.
pub fn structured_of(v: &Value) -> StructuredValue {
    match v {
        Value::Object(m) => StructuredValue::Fields(m.iter().map(|(k, v)| (k.clone(), structured_of(v))).collect()),
        Value::Array(a) => {
            StructuredValue::Fields(a.iter().enumerate().map(|(i, v)| (i.to_string(), structured_of(v))).collect())
        }
        Value::String(t) => StructuredValue::Text(t.clone()),
        other => StructuredValue::Text(other.to_string()),
    }
}

/// An `InstanceRef` (or plain JSON) as a value: strings, numbers, booleans and
/// null are text; any other instance is an object to expand by id.
pub fn value_of_ref(r: &Value, full_text: Option<String>) -> StructuredValue {
    if !r.is_object() {
        return structured_of(r);
    }
    let kind = r["kind"].as_str().unwrap_or("");
    let text = r["valueAsString"].as_str();
    match (kind, r["id"].as_str()) {
        ("Null", _) => StructuredValue::Text("null".into()),
        ("String" | "Int" | "Double" | "Bool", _) | (_, None) => {
            StructuredValue::Text(full_text.or_else(|| text.map(str::to_string)).unwrap_or_default())
        }
        (_, Some(id)) => StructuredValue::Object {
            id: id.to_string(),
            preview: text.or_else(|| r["class"]["name"].as_str()).unwrap_or("?").to_string(),
        },
    }
}

/// `Extension` event of any kind that is a log entry (SPEC-0011 section 7).
pub fn parse_extension(event: &Value, main_isolate: &IsolateRef) -> Option<LogRecord> {
    let kind = event["extensionKind"].as_str()?;
    if !is_log_extension(kind) {
        return None;
    }
    let isolate = isolate_of(event, main_isolate);
    Some(LogRecord {
        timestamp: time_of(event.get("timestamp")),
        isolate_id: isolate.id,
        isolate: isolate.name,
        source: LogSource::Extension,
        level: LogLevel::Info,
        logger_name: None,
        message: kind.to_string(),
        error: None,
        stack_trace: vec![],
        details: Some(structured_of(&event["extensionData"])),
    })
}

/// Turns `GC` events into entries, remembering each isolate's heap in use
/// to show the change since its previous GC.
#[derive(Default)]
pub struct GcRecorder {
    used: HashMap<String, u64>,
}

impl GcRecorder {
    pub fn add(&mut self, event: &Value, main_isolate: &IsolateRef) -> LogRecord {
        let isolate = isolate_of(event, main_isolate);
        let reason = event["reason"].as_str().unwrap_or("unknown");
        let used = ["new", "old"].iter().filter_map(|s| event[s]["used"].as_u64()).sum();
        let before = self.used.insert(isolate.id.clone(), used);
        let mut fields = vec![("reason".to_string(), StructuredValue::Text(reason.into()))];
        for space in ["new", "old"] {
            if event[space].is_object() {
                fields.push((space.into(), structured_of(&event[space])));
            }
        }
        LogRecord {
            timestamp: time_of(event.get("timestamp")),
            isolate_id: isolate.id,
            isolate: isolate.name,
            source: LogSource::Gc,
            level: LogLevel::Fine,
            logger_name: None,
            message: gc_message(reason, before, used),
            error: None,
            stack_trace: vec![],
            details: Some(StructuredValue::Fields(fields)),
        }
    }
}

/// Builds the record of a `Logging` event from the already completed strings.
pub fn log_record_of(
    event: &Value,
    main_isolate: &IsolateRef,
    message: Option<String>,
    logger_name: Option<String>,
    error: Option<String>,
    stack_trace: Option<String>,
) -> LogRecord {
    let rec = &event["logRecord"];
    let level = rec["level"].as_i64().unwrap_or_else(|| LogLevel::Info.value());
    let isolate = isolate_of(event, main_isolate);
    let field = |k: &str, full: Option<&String>| (k.to_string(), value_of_ref(&rec[k], full.cloned()));
    let details = StructuredValue::Fields(vec![
        field("level", None),
        field("loggerName", logger_name.as_ref()),
        field("sequenceNumber", None),
        field("time", None),
        field("error", error.as_ref()),
        field("stackTrace", stack_trace.as_ref()),
        field("zone", None),
    ]);
    LogRecord {
        timestamp: time_of(rec.get("time").or_else(|| event.get("timestamp"))),
        isolate_id: isolate.id,
        isolate: isolate.name,
        source: LogSource::Logging,
        level: LogLevel::from_value(level),
        logger_name: logger_name.filter(|n| !n.is_empty()),
        message: message.unwrap_or_default(),
        error,
        stack_trace: stack_trace.map(|t| parse_stack_trace(&t)).unwrap_or_default(),
        details: Some(details),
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

const STREAMS: [&str; 5] = ["Stdout", "Stderr", "Logging", "Extension", "GC"];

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

async fn logging_record(channel: &dyn VmChannel, event: &Value, main: &IsolateRef) -> Option<LogRecord> {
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

async fn run_collect(channel: Arc<dyn VmChannel>, main_isolate: MainIsolate, tx: mpsc::UnboundedSender<LogRecord>) {
    let mut events = channel.events(); // subscribe before listening: no event is missed
    for s in STREAMS {
        let _ = channel.listen_stream(s).await; // a stream the VM refuses is just silent
    }
    let mut writers = [WriteLineAssembler::new(LogSource::Stdout), WriteLineAssembler::new(LogSource::Stderr)];
    let mut deadlines: [Option<Instant>; 2] = [None, None];
    let mut gcs = GcRecorder::default();
    loop {
        let next = deadlines.iter().flatten().min().copied();
        tokio::select! {
            ev = events.recv() => {
                let StreamEvent { stream, event } = match ev {
                    Ok(e) => e,
                    Err(broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(broadcast::error::RecvError::Closed) => break,
                };
                let main = main_isolate();
                let records = match stream.as_str() {
                    s @ ("Stdout" | "Stderr") => {
                        let i = usize::from(s == "Stderr");
                        let out = writers[i].add(&event, &main);
                        deadlines[i] = writers[i].has_tail().then(|| Instant::now() + TAIL_FLUSH_DELAY);
                        out
                    }
                    "Logging" => logging_record(channel.as_ref(), &event, &main).await.into_iter().collect(),
                    "Extension" => parse_flutter_error(&event, &main).or_else(|| parse_extension(&event, &main)).into_iter().collect(),
                    "GC" if event["kind"] == "GC" => vec![gcs.add(&event, &main)],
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
    fn collect(&self, id: &SessionId, main_isolate: MainIsolate) -> mpsc::UnboundedReceiver<LogRecord> {
        let (tx, rx) = mpsc::unbounded_channel();
        if let Some(channel) = (self.channel_of)(id) {
            tokio::spawn(run_collect(channel, main_isolate, tx));
        }
        rx
    }

    async fn expand_object(
        &self,
        id: &SessionId,
        isolate_id: &str,
        object_id: &str,
    ) -> Option<Vec<(String, StructuredValue)>> {
        let channel = (self.channel_of)(id)?;
        let call = channel.call("getObject", obj(json!({"isolateId": isolate_id, "objectId": object_id})));
        // Timeout, RPC error or a Sentinel (Collected/Expired): the object is gone.
        let r = tokio::time::timeout(EXPANSION_TIMEOUT, call).await.ok()?.ok()?;
        fields_of(&r)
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

/// `Instance.fields` as name/value pairs; `None` for a Sentinel.
pub fn fields_of(instance: &Value) -> Option<Vec<(String, StructuredValue)>> {
    if instance["type"] == "Sentinel" {
        return None;
    }
    let fields = instance["fields"].as_array().map_or(&[][..], Vec::as_slice);
    Some(
        fields
            .iter()
            .map(|f| {
                let name = f["name"].as_str().or_else(|| f["decl"]["name"].as_str()).unwrap_or("?");
                (name.to_string(), value_of_ref(&f["value"], None))
            })
            .collect(),
    )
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

    fn main() -> IsolateRef {
        IsolateRef { id: "isolates/1".into(), name: "main".into() }
    }

    #[test]
    fn spec_0011_ca_03_post_event_becomes_an_extension_entry_with_its_data() {
        let ev = json!({"extensionKind": "my_app.login", "isolate": {"id": "isolates/2", "name": "bg"},
            "extensionData": {"user": "a"}});
        let r = parse_extension(&ev, &main()).unwrap();
        assert_eq!((r.source, r.level, r.message.as_str()), (LogSource::Extension, LogLevel::Info, "my_app.login"));
        assert_eq!(r.isolate_id, "isolates/2");
        let user = ("user".to_string(), StructuredValue::Text("a".into()));
        assert_eq!(r.details, Some(StructuredValue::Fields(vec![user])));
        assert!(parse_extension(&json!({"extensionKind": "Flutter.Frame"}), &main()).is_none());
    }

    #[test]
    fn spec_0011_ca_02_gc_event_is_a_fine_entry_with_the_change_since_the_last_one() {
        let mut gcs = GcRecorder::default();
        let ev = |used: u64| json!({"kind": "GC", "reason": "scavenge", "new": {"used": used}, "old": {"used": 0}});
        let first = gcs.add(&ev(4 << 20), &main());
        assert_eq!((first.source, first.level), (LogSource::Gc, LogLevel::Fine));
        assert!(first.message.starts_with("GC (scavenge)"));
        assert!(gcs.add(&ev(3 << 20), &main()).message.ends_with("(−1.0 MB)"));
    }

    #[test]
    fn spec_0011_logging_details_keep_objects_expandable() {
        let ev = json!({"logRecord": {"level": 800, "sequenceNumber": 3, "time": 1,
            "error": {"kind": "PlainInstance", "id": "objects/9", "class": {"name": "StateError"}},
            "zone": {"kind": "Null"}}});
        let r = log_record_of(&ev, &main(), None, None, None, None);
        let Some(StructuredValue::Fields(f)) = r.details else { panic!("no details") };
        let get = |k: &str| f.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone());
        assert_eq!(
            get("error"),
            Some(StructuredValue::Object { id: "objects/9".into(), preview: "StateError".into() })
        );
        assert_eq!(get("sequenceNumber"), Some(StructuredValue::Text("3".into())));
        assert_eq!(get("zone"), Some(StructuredValue::Text("null".into())));
    }

    #[test]
    fn spec_0011_ca_06_collected_object_has_no_fields() {
        assert!(fields_of(&json!({"type": "Sentinel", "kind": "Collected"})).is_none());
        let f = fields_of(&json!({"type": "Instance", "fields": [
            {"decl": {"name": "message"}, "value": {"kind": "String", "valueAsString": "boom"}}]}))
        .unwrap();
        assert_eq!(f, vec![("message".to_string(), StructuredValue::Text("boom".into()))]);
    }

    fn write(text: &str, t: i64) -> Value {
        json!({"bytes": base64::engine::general_purpose::STANDARD.encode(text), "timestamp": t})
    }

    #[test]
    fn writes_become_one_record_per_line_and_strip_the_apple_prefix() {
        let mut a = WriteLineAssembler::new(LogSource::Stdout);
        let r = a.add(&write("flutter: oi\nsegunda", 1), &main());
        assert_eq!(r.len(), 1);
        assert_eq!((r[0].message.as_str(), r[0].level), ("oi", LogLevel::Info));
        assert!(a.has_tail());
        let r = a.add(&write(" linha\n", 2), &main());
        assert_eq!((r[0].message.as_str(), r[0].timestamp), ("segunda linha", 1));
        assert!(!a.has_tail() && a.flush_tail().is_none());
    }

    #[test]
    fn stderr_is_severe_and_tail_can_be_flushed() {
        let mut a = WriteLineAssembler::new(LogSource::Stderr);
        assert!(a.add(&write("sem newline", 1), &main()).is_empty());
        let r = a.flush_tail().unwrap();
        assert_eq!((r.message.as_str(), r.level, r.source), ("sem newline", LogLevel::Severe, LogSource::Stderr));
    }

    #[test]
    fn flutter_error_carries_rendered_text_and_frames() {
        let ev = json!({"extensionKind": "Flutter.Error", "timestamp": 5, "extensionData": {
            "description": "boom", "renderedErrorText": "oops\n#0 f (package:a/b.dart:3:4)"}});
        let r = parse_flutter_error(&ev, &main()).unwrap();
        assert_eq!((r.message.as_str(), r.stack_trace.len()), ("boom", 1));
        assert!(parse_flutter_error(&json!({"extensionKind": "Other"}), &main()).is_none());
    }

    #[test]
    fn logging_level_rounds_down_and_empty_logger_is_dropped() {
        let ev = json!({"logRecord": {"level": 850, "time": 9}});
        let r = log_record_of(&ev, &main(), Some("m".into()), Some(String::new()), None, None);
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
