import 'dart:convert';

import '../domain/model/log_entry.dart';
import '../domain/model/log_level.dart';
import '../domain/model/log_source.dart';
import '../domain/services/stack_trace_parser.dart';

DateTime _time(Object? ms) => DateTime.fromMillisecondsSinceEpoch(
  ms is int ? ms : DateTime.now().millisecondsSinceEpoch,
);

/// Flutter on Apple platforms prefixes every `print` line with this.
const _applePrintPrefix = 'flutter: ';

/// Turns the `WriteEvent`s of one stream (`Stdout` or `Stderr`) into one
/// record per line (SPEC-0003 section 7). The VM may send a line and its
/// newline in separate events, so the unfinished tail waits for the rest.
/// shortcut: a multi-byte character split across two events decodes as
/// U+FFFD; chunked decoding is the fix if a tool ever hits it.
final class WriteLineAssembler {
  WriteLineAssembler(this.source);
  final LogSource source;

  String _tail = '';
  DateTime _tailTime = DateTime.fromMillisecondsSinceEpoch(0);
  String _tailIsolate = '';

  bool get hasTail => _tail.isNotEmpty;

  List<LogRecord> add(
    Map<String, Object?> event, {
    required String isolateName,
  }) {
    final bytes = event['bytes'];
    if (bytes is! String) return const [];
    final text = utf8.decode(base64Decode(bytes), allowMalformed: true);
    final time = _time(event['timestamp']);
    final isolate = _isolateName(event) ?? isolateName;
    final lines = (_tail + text).split('\n');
    final tail = lines.removeLast(); // '' when the text ended with a newline
    final records = [
      for (final line in lines)
        _record(line, _tail.isEmpty ? time : _tailTime, isolate),
    ];
    if (tail.isNotEmpty && _tail.isEmpty || lines.isNotEmpty) {
      _tailTime = time;
      _tailIsolate = isolate;
    }
    _tail = tail;
    return records;
  }

  /// The unfinished line, for when no newline arrives in time.
  LogRecord? flushTail() {
    if (_tail.isEmpty) return null;
    final r = _record(_tail, _tailTime, _tailIsolate);
    _tail = '';
    return r;
  }

  LogRecord _record(String line, DateTime time, String isolate) => LogRecord(
    timestamp: time,
    isolate: isolate,
    source: source,
    level: source == LogSource.stderr ? LogLevel.severe : LogLevel.info,
    message: source == LogSource.stdout && line.startsWith(_applePrintPrefix)
        ? line.substring(_applePrintPrefix.length)
        : line,
  );
}

/// `Extension` event of kind `Flutter.Error`; other kinds yield `null`.
LogRecord? parseFlutterError(
  Map<String, Object?> event, {
  required String isolateName,
}) {
  if (event['extensionKind'] != 'Flutter.Error') return null;
  final data = event['extensionData'];
  if (data is! Map) return null;
  final rendered = data['renderedErrorText'];
  return LogRecord(
    timestamp: _time(event['timestamp']),
    isolate: _isolateName(event) ?? isolateName,
    source: LogSource.flutterError,
    level: LogLevel.severe,
    message: '${data['description'] ?? ''}',
    error: rendered is String ? rendered : null,
    stackTrace: rendered is String
        ? StackTraceParser.parse(rendered)
        : const [],
  );
}

String? _isolateName(Map<String, Object?> event) {
  final iso = event['isolate'];
  final name = iso is Map ? iso['name'] : null;
  return name is String && name.isNotEmpty ? name : null;
}

String? isolateIdOf(Map<String, Object?> event) {
  final iso = event['isolate'];
  final id = iso is Map ? iso['id'] : null;
  return id is String ? id : null;
}

/// An `InstanceRef` the VM truncated: needs a `getObject` to complete.
bool isTruncatedString(Object? ref) =>
    ref is Map && ref['valueAsStringIsTruncated'] == true;

/// String content of an `InstanceRef`, `null` for Null instances or non-strings.
String? stringOf(Object? ref) {
  if (ref is! Map || ref['kind'] == 'Null') return null;
  final v = ref['valueAsString'];
  return v is String ? v : null;
}

/// Builds the record of a `Logging` event; [message], [error] and
/// [stackTrace] are the already completed strings of the `logRecord`.
LogRecord logRecordOf(
  Map<String, Object?> event, {
  required String isolateName,
  required String? message,
  required String? loggerName,
  required String? error,
  required String? stackTrace,
}) {
  final rec = (event['logRecord'] as Map?) ?? const {};
  final level = rec['level'];
  return LogRecord(
    timestamp: _time(rec['time'] ?? event['timestamp']),
    isolate: _isolateName(event) ?? isolateName,
    source: LogSource.logging,
    level: LogLevel.fromValue(level is int ? level : LogLevel.info.value),
    loggerName: (loggerName == null || loggerName.isEmpty) ? null : loggerName,
    message: message ?? '',
    error: error,
    stackTrace: stackTrace == null
        ? const []
        : StackTraceParser.parse(stackTrace),
  );
}
