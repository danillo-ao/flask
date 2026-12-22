//! Agregado ConsoleLog e regras do debug console (SPEC-0003 seção 5, SPEC-0011 seção 5).
use crate::shared_kernel::{SessionId, SourceLocation, time};
use regex::Regex;
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};

pub const CONSOLE_BUFFER_CAPACITY: usize = 20_000;

/// Levels follow `package:logging` values.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum LogLevel {
    Finest,
    Finer,
    Fine,
    Config,
    Info,
    Warning,
    Severe,
    Shout,
}

impl LogLevel {
    pub const ALL: [LogLevel; 8] =
        [Self::Finest, Self::Finer, Self::Fine, Self::Config, Self::Info, Self::Warning, Self::Severe, Self::Shout];

    pub fn value(self) -> i64 {
        match self {
            Self::Finest => 300,
            Self::Finer => 400,
            Self::Fine => 500,
            Self::Config => 700,
            Self::Info => 800,
            Self::Warning => 900,
            Self::Severe => 1000,
            Self::Shout => 1200,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Finest => "finest",
            Self::Finer => "finer",
            Self::Fine => "fine",
            Self::Config => "config",
            Self::Info => "info",
            Self::Warning => "warning",
            Self::Severe => "severe",
            Self::Shout => "shout",
        }
    }

    /// Rounds down to the nearest known level; below `finest` clamps to it.
    pub fn from_value(value: i64) -> Self {
        Self::ALL.into_iter().rfind(|l| l.value() <= value).unwrap_or(Self::Finest)
    }
}

/// Glossary: Faixa de nível (SPEC-0030).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LevelBand {
    Fine,
    Config,
    Info,
    Warning,
    Severe,
}

impl LevelBand {
    pub const ALL: [LevelBand; 5] = [Self::Fine, Self::Config, Self::Info, Self::Warning, Self::Severe];

    pub fn of(level: LogLevel) -> Self {
        match level {
            LogLevel::Finest | LogLevel::Finer | LogLevel::Fine => Self::Fine,
            LogLevel::Config => Self::Config,
            LogLevel::Info => Self::Info,
            LogLevel::Warning => Self::Warning,
            LogLevel::Severe | LogLevel::Shout => Self::Severe,
        }
    }

    /// Minimum level the band's chip selects.
    pub fn min_level(self) -> LogLevel {
        match self {
            Self::Fine => LogLevel::Finest,
            Self::Config => LogLevel::Config,
            Self::Info => LogLevel::Info,
            Self::Warning => LogLevel::Warning,
            Self::Severe => LogLevel::Severe,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Fine => "Fine",
            Self::Config => "Config",
            Self::Info => "Info",
            Self::Warning => "Warning",
            Self::Severe => "Severe",
        }
    }

    fn index(self) -> usize {
        self as usize
    }
}

/// Glossary: Origem do log.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LogSource {
    Stdout,
    Stderr,
    Logging,
    FlutterError,
    Gc,
    Extension,
}

impl LogSource {
    pub const ALL: [LogSource; 6] =
        [Self::Stdout, Self::Stderr, Self::Logging, Self::FlutterError, Self::Gc, Self::Extension];

    pub fn name(self) -> &'static str {
        match self {
            Self::Stdout => "stdout",
            Self::Stderr => "stderr",
            Self::Logging => "logging",
            Self::FlutterError => "flutterError",
            Self::Gc => "gc",
            Self::Extension => "extension",
        }
    }

    /// `gc` and `extension` start hidden (SPEC-0011 section 8).
    pub fn shown_by_default(self) -> bool {
        !matches!(self, Self::Gc | Self::Extension)
    }
}

/// `Flutter.Error` has its own source; frames and rebuilds belong to Performance.
pub fn is_log_extension(kind: &str) -> bool {
    !matches!(kind, "Flutter.Error" | "Flutter.Frame" | "Flutter.RebuiltWidgets")
}

/// `GC (<reason>)` plus the heap in use after it and the change since the
/// isolate's previous GC, when known.
pub fn gc_message(reason: &str, used_before: Option<u64>, used_after: u64) -> String {
    let mb = |b: f64| b / (1024.0 * 1024.0);
    let mut text = format!("GC ({reason}) heap {:.1} MB", mb(used_after as f64));
    if let Some(before) = used_before {
        let delta = mb(used_after as f64 - before as f64);
        text.push_str(&format!(" ({}{:.1} MB)", if delta < 0.0 { "−" } else { "+" }, delta.abs()));
    }
    text
}

/// Structured fields of an entry: name/value pairs whose values may be Dart
/// objects expanded on demand by `id` (SPEC-0011 section 5).
#[derive(Clone, Debug, PartialEq)]
pub enum StructuredValue {
    Text(String),
    Object { id: String, preview: String },
    Fields(Vec<(String, StructuredValue)>),
}

/// One line of a stack trace; `location` is set when it names a `file:` or
/// `package:` source with a line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StackFrame {
    pub text: String,
    pub location: Option<SourceLocation>,
}

/// Glossary: Entrada de log. Value object.
#[derive(Clone, Debug, PartialEq)]
pub struct LogEntry {
    pub sequence: u64,
    pub timestamp: i64,
    pub isolate_id: String,
    /// Isolate name; always present, even after the isolate exits.
    pub isolate: String,
    pub source: LogSource,
    pub level: LogLevel,
    pub logger_name: Option<String>,
    pub message: String,
    pub error: Option<String>,
    pub stack_trace: Vec<StackFrame>,
    pub details: Option<StructuredValue>,
}

impl LogEntry {
    pub fn expandable(&self) -> bool {
        self.error.is_some() || !self.stack_trace.is_empty() || self.details.is_some()
    }
}

/// A log record as collected from the app, before the aggregate numbers it.
#[derive(Clone, Debug, PartialEq)]
pub struct LogRecord {
    pub timestamp: i64,
    pub isolate_id: String,
    /// Isolate name; always present, even after the isolate exits.
    pub isolate: String,
    pub source: LogSource,
    pub level: LogLevel,
    pub logger_name: Option<String>,
    pub message: String,
    pub error: Option<String>,
    pub stack_trace: Vec<StackFrame>,
    pub details: Option<StructuredValue>,
}

/// Events published by Console.
#[derive(Clone, Debug)]
pub enum ConsoleEvent {
    LogEntryAppended {
        session_id: SessionId,
        entry: Arc<LogEntry>,
    },
    Cleared {
        session_id: SessionId,
    },
    /// SPEC-0029.
    LogFileStarted {
        session_id: SessionId,
        path: PathBuf,
    },
    LogFileFailed {
        session_id: SessionId,
        reason: String,
    },
    LogFileClosed {
        session_id: SessionId,
        written_count: u64,
    },
}

/// Aggregate: the bounded log of one session. `sequence` is monotonic for
/// the session and survives `clear`.
pub struct ConsoleLog {
    session_id: SessionId,
    capacity: usize,
    buffer: VecDeque<Arc<LogEntry>>,
    next_sequence: u64,
    dropped: usize,
    by_band: [usize; 5],
    by_logger: HashMap<String, usize>,
}

impl ConsoleLog {
    pub fn new(session_id: SessionId) -> Self {
        Self::with_capacity(session_id, CONSOLE_BUFFER_CAPACITY)
    }

    pub fn with_capacity(session_id: SessionId, capacity: usize) -> Self {
        Self {
            session_id,
            capacity,
            buffer: VecDeque::new(),
            next_sequence: 0,
            dropped: 0,
            by_band: [0; 5],
            by_logger: HashMap::new(),
        }
    }

    pub fn len(&self) -> usize {
        self.buffer.len()
    }
    pub fn is_empty(&self) -> bool {
        self.buffer.is_empty()
    }
    pub fn dropped_count(&self) -> usize {
        self.dropped
    }
    pub fn entries(&self) -> impl Iterator<Item = &Arc<LogEntry>> {
        self.buffer.iter()
    }
    /// Retained entries in `band` (SPEC-0030).
    pub fn band_count(&self, band: LevelBand) -> usize {
        self.by_band[band.index()]
    }
    /// Retained entries per logger name.
    pub fn logger_counts(&self) -> &HashMap<String, usize> {
        &self.by_logger
    }

    fn count(&mut self, e: &LogEntry, added: bool) {
        let band = &mut self.by_band[LevelBand::of(e.level).index()];
        *band = if added { *band + 1 } else { *band - 1 };
        let Some(name) = &e.logger_name else { return };
        if added {
            *self.by_logger.entry(name.clone()).or_default() += 1;
        } else if let Some(n) = self.by_logger.get_mut(name) {
            *n -= 1;
            if *n == 0 {
                self.by_logger.remove(name);
            }
        }
    }

    pub fn append(&mut self, r: LogRecord) -> ConsoleEvent {
        let entry = Arc::new(LogEntry {
            sequence: self.next_sequence,
            timestamp: r.timestamp,
            isolate_id: r.isolate_id,
            isolate: r.isolate,
            source: r.source,
            level: r.level,
            logger_name: r.logger_name,
            message: r.message,
            error: r.error,
            stack_trace: r.stack_trace,
            details: r.details,
        });
        self.next_sequence += 1;
        self.count(&entry, true);
        self.buffer.push_back(entry.clone());
        if self.buffer.len() > self.capacity
            && let Some(old) = self.buffer.pop_front()
        {
            self.count(&old, false);
            self.dropped += 1;
        }
        ConsoleEvent::LogEntryAppended { session_id: self.session_id.clone(), entry }
    }

    pub fn clear(&mut self) -> ConsoleEvent {
        self.buffer.clear();
        self.dropped = 0;
        self.by_band = [0; 5];
        self.by_logger.clear();
        ConsoleEvent::Cleared { session_id: self.session_id.clone() }
    }
}

/// Entries of one logger, or of one `[source]` for entries without a logger.
#[derive(Clone, Debug, PartialEq)]
pub struct LogGroup {
    pub key: String,
    /// Oldest first.
    pub entries: Vec<Arc<LogEntry>>,
}

/// Groups by logger (SPEC-0030): the group with the newest entry comes first.
pub fn group_by_logger(entries: &[Arc<LogEntry>]) -> Vec<LogGroup> {
    let mut groups: Vec<LogGroup> = vec![];
    let mut index: HashMap<String, usize> = HashMap::new();
    for e in entries {
        let key = e.logger_name.clone().unwrap_or_else(|| format!("[{}]", e.source.name()));
        let i = *index.entry(key.clone()).or_insert_with(|| {
            groups.push(LogGroup { key, entries: vec![] });
            groups.len() - 1
        });
        groups[i].entries.push(e.clone());
    }
    groups.sort_by_key(|g| std::cmp::Reverse(g.entries.last().map_or(0, |e| e.sequence)));
    groups
}

/// File format of an export or of "Salvar em disco" (SPEC-0029), chosen by extension.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogFileFormat {
    Text,
    Jsonl,
}

impl LogFileFormat {
    pub fn of(path: &Path) -> Self {
        match path.extension() {
            Some(e) if e.eq_ignore_ascii_case("jsonl") => Self::Jsonl,
            _ => Self::Text,
        }
    }

    /// One entry, ending in a newline.
    pub fn format(self, e: &LogEntry, utc_offset_secs: i32) -> String {
        match self {
            Self::Text => format_log_line(e, utc_offset_secs),
            Self::Jsonl => format_jsonl(e, utc_offset_secs),
        }
    }
}

/// `HH:MM:SS.mmm LEVEL [source/logger] message`; continuation lines, the
/// error and the stack trace follow indented by two spaces.
pub fn format_log_line(e: &LogEntry, utc_offset_secs: i32) -> String {
    let tag = match &e.logger_name {
        Some(n) => format!("{}/{n}", e.source.name()),
        None => e.source.name().to_string(),
    };
    let mut lines = e.message.lines();
    let first = lines.next().unwrap_or("");
    let mut out =
        format!("{} {} [{tag}] {first}\n", time::clock(e.timestamp, utc_offset_secs), e.level.name().to_uppercase());
    let rest = lines.chain(e.error.iter().flat_map(|x| x.lines())).chain(e.stack_trace.iter().map(|f| f.text.as_str()));
    for l in rest {
        out.push_str("  ");
        out.push_str(l);
        out.push('\n');
    }
    out
}

/// One JSON object per line; `logger`, `error` and `stackTrace` only when present.
pub fn format_jsonl(e: &LogEntry, utc_offset_secs: i32) -> String {
    let mut v = serde_json::json!({
        "time": time::iso8601(e.timestamp, utc_offset_secs),
        "level": e.level.name(),
        "source": e.source.name(),
        "isolate": e.isolate,
        "message": e.message,
    });
    if let Some(n) = &e.logger_name {
        v["logger"] = n.clone().into();
    }
    if let Some(x) = &e.error {
        v["error"] = x.clone().into();
    }
    if !e.stack_trace.is_empty() {
        v["stackTrace"] = e.stack_trace.iter().map(|f| f.text.as_str()).collect::<Vec<_>>().join("\n").into();
    }
    format!("{v}\n")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LogFileState {
    Active,
    Failed(String),
    Closed,
}

/// Glossary: Gravação de log em disco. Entity, at most one per session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogFileSink {
    pub session_id: SessionId,
    pub path: PathBuf,
    pub format: LogFileFormat,
    written_count: u64,
    state: LogFileState,
}

impl LogFileSink {
    pub fn new(session_id: SessionId, path: PathBuf) -> (Self, ConsoleEvent) {
        let format = LogFileFormat::of(&path);
        let event = ConsoleEvent::LogFileStarted { session_id: session_id.clone(), path: path.clone() };
        (Self { session_id, path, format, written_count: 0, state: LogFileState::Active }, event)
    }
    pub fn written_count(&self) -> u64 {
        self.written_count
    }
    pub fn state(&self) -> &LogFileState {
        &self.state
    }
    pub fn is_active(&self) -> bool {
        self.state == LogFileState::Active
    }
    pub fn record_written(&mut self, count: u64) {
        if self.is_active() {
            self.written_count += count;
        }
    }
    /// A write failed: nothing more is written.
    pub fn fail(&mut self, reason: String) -> Option<ConsoleEvent> {
        if !self.is_active() {
            return None;
        }
        self.state = LogFileState::Failed(reason.clone());
        Some(ConsoleEvent::LogFileFailed { session_id: self.session_id.clone(), reason })
    }
    /// Turned off or the session ended. `None` when it already was not writing.
    pub fn close(&mut self) -> Option<ConsoleEvent> {
        if !self.is_active() {
            return None;
        }
        self.state = LogFileState::Closed;
        Some(ConsoleEvent::LogFileClosed { session_id: self.session_id.clone(), written_count: self.written_count })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EvaluationState {
    Running,
    Succeeded,
    Failed,
}

/// Glossary: Avaliação.
#[derive(Clone, Debug)]
pub struct Evaluation {
    pub expression: String,
    state: EvaluationState,
    result_text: Option<String>,
    error_text: Option<String>,
}

impl Evaluation {
    /// Blank expressions are rejected (the error is the user-facing reason).
    pub fn start(expression: &str) -> Result<Self, String> {
        let trimmed = expression.trim();
        if trimmed.is_empty() {
            return Err("Expressão vazia.".into());
        }
        Ok(Self { expression: trimmed.into(), state: EvaluationState::Running, result_text: None, error_text: None })
    }

    pub fn state(&self) -> EvaluationState {
        self.state
    }
    pub fn result_text(&self) -> Option<&str> {
        self.result_text.as_deref()
    }
    pub fn error_text(&self) -> Option<&str> {
        self.error_text.as_deref()
    }

    pub fn succeed(&mut self, text: String) {
        if self.state == EvaluationState::Running {
            self.state = EvaluationState::Succeeded;
            self.result_text = Some(text);
        }
    }

    pub fn fail(&mut self, text: String) {
        if self.state == EvaluationState::Running {
            self.state = EvaluationState::Failed;
            self.error_text = Some(text);
        }
    }
}

static LOCATION: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"((?:package:|file://)[^\s()]*?\.dart):(\d+)(?::(\d+))?").expect("valid regex"));
static FRAME_LINE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\s*(#\d+|<asynchronous suspension>)").expect("valid regex"));

/// Turns the text of a Dart stack trace into frames (SPEC-0003 section 5).
pub fn parse_stack_trace(text: &str) -> Vec<StackFrame> {
    text.split('\n')
        .filter_map(|raw| {
            let line = raw.trim_end();
            let m = LOCATION.captures(line);
            if m.is_none() && !FRAME_LINE.is_match(line) {
                return None;
            }
            let location = m.and_then(|c| {
                Some(SourceLocation {
                    uri: c[1].to_string(),
                    line: c[2].parse().ok()?,
                    column: c.get(3).and_then(|g| g.as_str().parse().ok()),
                })
            });
            Some(StackFrame { text: line.trim().to_string(), location })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(msg: &str) -> LogRecord {
        LogRecord {
            timestamp: 0,
            isolate_id: "isolates/1".into(),
            isolate: "main".into(),
            source: LogSource::Stdout,
            level: LogLevel::Info,
            logger_name: None,
            message: msg.into(),
            error: None,
            stack_trace: vec![],
            details: None,
        }
    }

    #[test]
    fn spec_0011_ca_04_frames_and_rebuilds_are_not_log_extensions() {
        assert!(!is_log_extension("Flutter.Frame"));
        assert!(!is_log_extension("Flutter.RebuiltWidgets"));
        assert!(!is_log_extension("Flutter.Error"));
        assert!(is_log_extension("my_app.login") && is_log_extension("Flutter.Navigation"));
    }

    #[test]
    fn spec_0011_ca_02_gc_message_starts_with_the_reason_and_shows_the_change() {
        let mb = 1024 * 1024;
        assert_eq!(gc_message("scavenge", None, 10 * mb), "GC (scavenge) heap 10.0 MB");
        assert_eq!(gc_message("scavenge", Some(12 * mb), 10 * mb), "GC (scavenge) heap 10.0 MB (−2.0 MB)");
    }

    #[test]
    fn spec_0011_ca_10_gc_and_extension_start_hidden() {
        let hidden: Vec<_> = LogSource::ALL.into_iter().filter(|s| !s.shown_by_default()).collect();
        assert_eq!(hidden, [LogSource::Gc, LogSource::Extension]);
    }

    #[test]
    fn log_level_rounds_down() {
        assert_eq!(LogLevel::from_value(850), LogLevel::Info);
        assert_eq!(LogLevel::from_value(10), LogLevel::Finest);
        assert_eq!(LogLevel::from_value(5000), LogLevel::Shout);
    }

    #[test]
    fn buffer_drops_oldest_and_sequence_survives_clear() {
        let mut log = ConsoleLog::with_capacity(SessionId("s".into()), 2);
        for m in ["a", "b", "c"] {
            log.append(record(m));
        }
        assert_eq!((log.len(), log.dropped_count()), (2, 1));
        assert_eq!(log.entries().next().unwrap().message, "b");
        log.clear();
        log.append(record("d"));
        assert_eq!(log.entries().next().unwrap().sequence, 3);
        assert_eq!(log.dropped_count(), 0);
    }

    #[test]
    fn evaluation_rejects_blank_and_settles_once() {
        assert_eq!(Evaluation::start("  ").unwrap_err(), "Expressão vazia.");
        let mut e = Evaluation::start(" 1+1 ").unwrap();
        assert_eq!(e.expression, "1+1");
        e.succeed("2".into());
        e.fail("late".into());
        assert_eq!((e.state(), e.result_text()), (EvaluationState::Succeeded, Some("2")));
    }

    #[test]
    fn stack_trace_frames_carry_locations() {
        let frames = parse_stack_trace(
            "#0      main (package:sample_app/main.dart:42:7)\n#1  other\nnoise\n<asynchronous suspension>",
        );
        assert_eq!(frames.len(), 3);
        let loc = frames[0].location.as_ref().unwrap();
        assert_eq!((loc.uri.as_str(), loc.line, loc.column), ("package:sample_app/main.dart", 42, Some(7)));
        assert!(frames[1].location.is_none());
    }

    #[test]
    fn spec_0003_ca_07_buffer_keeps_20000_and_counts_the_dropped_one() {
        let mut log = ConsoleLog::new(SessionId("s".into()));
        for i in 0..=CONSOLE_BUFFER_CAPACITY {
            log.append(record(&i.to_string()));
        }
        assert_eq!((log.len(), log.dropped_count()), (20_000, 1));
        assert_eq!(log.entries().next().unwrap().message, "1");
    }

    /// 2026-12-21 14:01:08.114 at UTC-3.
    const AT: i64 = 1_797_872_468_114;
    const BRT: i32 = -3 * 3600;

    fn entry(source: LogSource, level: LogLevel, logger: Option<&str>, msg: &str) -> LogEntry {
        LogEntry {
            sequence: 0,
            timestamp: AT,
            isolate_id: "isolates/1".into(),
            isolate: "main".into(),
            source,
            level,
            logger_name: logger.map(Into::into),
            message: msg.into(),
            error: None,
            stack_trace: vec![],
            details: None,
        }
    }

    #[test]
    fn spec_0029_ca_01_text_line_has_time_level_and_origin() {
        let w = entry(LogSource::Logging, LogLevel::Warning, Some("http"), "mensagem");
        assert_eq!(format_log_line(&w, BRT), "14:01:08.114 WARNING [logging/http] mensagem\n");
        let o = entry(LogSource::Stdout, LogLevel::Info, None, "mensagem");
        assert_eq!(format_log_line(&o, BRT), "14:01:08.114 INFO [stdout] mensagem\n");
    }

    #[test]
    fn spec_0029_ca_02_following_lines_are_indented_by_two_spaces() {
        let mut e = entry(LogSource::Logging, LogLevel::Severe, Some("app"), "um\ndois");
        e.error = Some("Boom".into());
        e.stack_trace = vec![StackFrame { text: "#0 main (file:///a.dart:1:1)".into(), location: None }];
        assert_eq!(
            format_log_line(&e, BRT),
            "14:01:08.114 SEVERE [logging/app] um\n  dois\n  Boom\n  #0 main (file:///a.dart:1:1)\n"
        );
    }

    #[test]
    fn spec_0029_ca_03_jsonl_has_the_fields_and_logger_only_when_present() {
        let line = format_jsonl(&entry(LogSource::Stdout, LogLevel::Info, None, "oi"), BRT);
        assert!(line.ends_with('\n') && !line.trim_end().contains('\n'));
        let v: serde_json::Value = serde_json::from_str(&line).unwrap();
        assert_eq!(v["time"], "2026-12-21T14:01:08.114-03:00");
        assert_eq!((v["level"].as_str(), v["source"].as_str()), (Some("info"), Some("stdout")));
        assert_eq!((v["isolate"].as_str(), v["message"].as_str()), (Some("main"), Some("oi")));
        assert!(v.get("logger").is_none() && v.get("error").is_none() && v.get("stackTrace").is_none());
        let v: serde_json::Value =
            serde_json::from_str(&format_jsonl(&entry(LogSource::Logging, LogLevel::Fine, Some("db"), "x"), 0))
                .unwrap();
        assert_eq!(v["logger"], "db");
    }

    #[test]
    fn spec_0029_format_follows_the_extension() {
        assert_eq!(LogFileFormat::of(Path::new("/a/b.JSONL")), LogFileFormat::Jsonl);
        assert_eq!(LogFileFormat::of(Path::new("/a/b.log")), LogFileFormat::Text);
        assert_eq!(LogFileFormat::of(Path::new("/a/b")), LogFileFormat::Text);
    }

    #[test]
    fn spec_0029_ca_06_and_07_sink_stops_counting_once_failed_or_closed() {
        let (mut s, _) = LogFileSink::new(SessionId("s".into()), "/tmp/a.log".into());
        s.record_written(3);
        assert!(matches!(s.fail("disk full".into()), Some(ConsoleEvent::LogFileFailed { .. })));
        s.record_written(1);
        assert_eq!((s.written_count(), s.state().clone()), (3, LogFileState::Failed("disk full".into())));
        assert!(s.close().is_none() && s.fail("x".into()).is_none());
        let (mut s, _) = LogFileSink::new(SessionId("s".into()), "/tmp/a.log".into());
        s.record_written(2);
        assert!(matches!(s.close(), Some(ConsoleEvent::LogFileClosed { written_count: 2, .. })));
        s.record_written(1);
        assert_eq!(s.written_count(), 2);
    }

    fn logged(level: LogLevel, logger: Option<&str>) -> LogRecord {
        LogRecord { level, logger_name: logger.map(Into::into), ..record("m") }
    }

    #[test]
    fn spec_0030_ca_01_bands_count_their_levels() {
        let mut log = ConsoleLog::new(SessionId("s".into()));
        for l in [LogLevel::Finest, LogLevel::Fine, LogLevel::Info, LogLevel::Shout, LogLevel::Severe] {
            log.append(logged(l, None));
        }
        let counts: Vec<_> = LevelBand::ALL.iter().map(|b| log.band_count(*b)).collect();
        assert_eq!(counts, [2, 0, 1, 0, 2]);
    }

    #[test]
    fn spec_0030_ca_02_a_dropped_entry_leaves_its_band_and_logger() {
        let mut log = ConsoleLog::with_capacity(SessionId("s".into()), 2);
        log.append(logged(LogLevel::Severe, Some("http")));
        log.append(logged(LogLevel::Info, None));
        log.append(logged(LogLevel::Info, None));
        assert_eq!((log.band_count(LevelBand::Severe), log.band_count(LevelBand::Info)), (0, 2));
        assert!(log.logger_counts().is_empty());
        let total: usize = LevelBand::ALL.iter().map(|b| log.band_count(*b)).sum();
        assert_eq!(total, log.len());
    }

    #[test]
    fn spec_0030_ca_03_cleared_zeroes_every_counter() {
        let mut log = ConsoleLog::new(SessionId("s".into()));
        log.append(logged(LogLevel::Warning, Some("auth")));
        log.clear();
        assert!(LevelBand::ALL.iter().all(|b| log.band_count(*b) == 0) && log.logger_counts().is_empty());
    }

    #[test]
    fn spec_0030_ca_04_chips_select_the_band_minimum() {
        assert_eq!(LevelBand::Warning.min_level(), LogLevel::Warning);
        assert_eq!(LevelBand::Fine.min_level(), LogLevel::Finest);
    }

    #[test]
    fn spec_0030_ca_05_logger_counts() {
        let mut log = ConsoleLog::new(SessionId("s".into()));
        for _ in 0..3 {
            log.append(logged(LogLevel::Info, Some("http")));
        }
        assert_eq!(log.logger_counts().get("http"), Some(&3));
    }

    #[test]
    fn spec_0030_ca_06_groups_by_logger_newest_group_first() {
        let mut log = ConsoleLog::new(SessionId("s".into()));
        log.append(logged(LogLevel::Info, Some("http")));
        log.append(logged(LogLevel::Info, Some("auth")));
        log.append(logged(LogLevel::Info, None));
        log.append(logged(LogLevel::Info, Some("http")));
        let entries: Vec<_> = log.entries().cloned().collect();
        let groups = group_by_logger(&entries);
        let keys: Vec<_> = groups.iter().map(|g| g.key.as_str()).collect();
        assert_eq!(keys, ["http", "[stdout]", "auth"]);
        assert_eq!(groups[0].entries.iter().map(|e| e.sequence).collect::<Vec<_>>(), [0, 3]);
    }

    #[test]
    fn spec_0030_nfr_groups_twenty_thousand_entries_fast() {
        let mut log = ConsoleLog::new(SessionId("s".into()));
        for i in 0..20_000 {
            log.append(logged(LogLevel::Info, Some(["a", "b", "c"][i % 3])));
        }
        let entries: Vec<_> = log.entries().cloned().collect();
        let t = std::time::Instant::now();
        assert_eq!(group_by_logger(&entries).len(), 3);
        assert!(t.elapsed() < std::time::Duration::from_millis(100));
    }
}
