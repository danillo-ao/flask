import 'dart:collection';

import '../../../../shared_kernel/domain/domain_event.dart';
import '../../../../shared_kernel/domain/session_id.dart';
import '../events/console_events.dart';
import 'log_entry.dart';

const consoleBufferCapacity = 20000;

/// Aggregate: the bounded log of one session (SPEC-0003 section 5).
/// `sequence` is monotonic for the session and survives [clear].
final class ConsoleLog {
  ConsoleLog(this.sessionId, {this.capacity = consoleBufferCapacity});

  final SessionId sessionId;
  final int capacity;

  final _buffer = ListQueue<LogEntry>();
  int _nextSequence = 0;
  int _dropped = 0;

  List<LogEntry> get entries => List.unmodifiable(_buffer);
  int get length => _buffer.length;
  int get droppedCount => _dropped;

  /// Entries in order, without copying.
  Iterable<LogEntry> get view => _buffer;

  DomainEvent append(LogRecord r, DateTime at) {
    final entry = LogEntry(
      sequence: _nextSequence++,
      timestamp: r.timestamp,
      isolate: r.isolate,
      source: r.source,
      level: r.level,
      loggerName: r.loggerName,
      message: r.message,
      error: r.error,
      stackTrace: r.stackTrace,
    );
    _buffer.addLast(entry);
    if (_buffer.length > capacity) {
      _buffer.removeFirst();
      _dropped++;
    }
    return LogEntryAppended(occurredAt: at, sessionId: sessionId, entry: entry);
  }

  DomainEvent clear(DateTime at) {
    _buffer.clear();
    _dropped = 0;
    return ConsoleCleared(occurredAt: at, sessionId: sessionId);
  }
}
