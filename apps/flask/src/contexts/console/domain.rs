//! Agregado ConsoleLog e regras do debug console (SPEC-0003 seção 5, SPEC-0011 seção 5).
use crate::shared_kernel::{SessionId, SourceLocation};
use regex::Regex;
use std::collections::VecDeque;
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
    LogEntryAppended { session_id: SessionId, entry: Arc<LogEntry> },
    Cleared { session_id: SessionId },
}

/// Aggregate: the bounded log of one session. `sequence` is monotonic for
/// the session and survives `clear`.
pub struct ConsoleLog {
    session_id: SessionId,
    capacity: usize,
    buffer: VecDeque<Arc<LogEntry>>,
    next_sequence: u64,
    dropped: usize,
}

impl ConsoleLog {
    pub fn new(session_id: SessionId) -> Self {
        Self::with_capacity(session_id, CONSOLE_BUFFER_CAPACITY)
    }

    pub fn with_capacity(session_id: SessionId, capacity: usize) -> Self {
        Self { session_id, capacity, buffer: VecDeque::new(), next_sequence: 0, dropped: 0 }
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
        self.buffer.push_back(entry.clone());
        if self.buffer.len() > self.capacity {
            self.buffer.pop_front();
            self.dropped += 1;
        }
        ConsoleEvent::LogEntryAppended { session_id: self.session_id.clone(), entry }
    }

    pub fn clear(&mut self) -> ConsoleEvent {
        self.buffer.clear();
        self.dropped = 0;
        ConsoleEvent::Cleared { session_id: self.session_id.clone() }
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
}
