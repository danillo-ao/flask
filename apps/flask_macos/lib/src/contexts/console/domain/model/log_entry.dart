import 'log_level.dart';
import 'log_source.dart';
import 'stack_frame.dart';

/// Glossary: Entrada de log. Value object.
final class LogEntry {
  const LogEntry({
    required this.sequence,
    required this.timestamp,
    required this.isolate,
    required this.source,
    required this.level,
    required this.message,
    this.loggerName,
    this.error,
    this.stackTrace = const [],
  });

  final int sequence;
  final DateTime timestamp;
  final String isolate;
  final LogSource source;
  final LogLevel level;
  final String? loggerName;
  final String message;
  final String? error;
  final List<StackFrame> stackTrace;

  bool get expandable => error != null || stackTrace.isNotEmpty;
}

/// A log record as collected from the app, before the aggregate numbers it.
final class LogRecord {
  const LogRecord({
    required this.timestamp,
    required this.isolate,
    required this.source,
    required this.level,
    required this.message,
    this.loggerName,
    this.error,
    this.stackTrace = const [],
  });
  final DateTime timestamp;
  final String isolate;
  final LogSource source;
  final LogLevel level;
  final String? loggerName;
  final String message;
  final String? error;
  final List<StackFrame> stackTrace;
}
