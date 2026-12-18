import '../../../../shared_kernel/domain/session_id.dart';
import '../../domain/model/evaluation.dart' show EvaluationState;
import '../../domain/model/log_entry.dart' show LogEntry;
import '../../domain/model/log_level.dart' show LogLevel;
import '../../domain/model/log_source.dart' show LogSource;
import '../../domain/model/stack_frame.dart' show StackFrame;

export '../../domain/model/evaluation.dart' show EvaluationState;
export '../../domain/model/log_entry.dart' show LogEntry;
export '../../domain/model/log_level.dart' show LogLevel;
export '../../domain/model/log_source.dart' show LogSource;
export '../../domain/model/stack_frame.dart' show StackFrame;

/// Console filters; the buffer is never touched by them.
final class ConsoleFilter {
  const ConsoleFilter({
    this.minLevel = LogLevel.finest,
    this.sources = const {...LogSource.values},
    this.text = '',
  });
  final LogLevel minLevel;
  final Set<LogSource> sources;

  /// Case-insensitive substring of message, error or logger name.
  final String text;

  bool matches(LogEntry e) {
    if (e.level.value < minLevel.value || !sources.contains(e.source)) {
      return false;
    }
    if (text.isEmpty) return true;
    final needle = text.toLowerCase();
    return e.message.toLowerCase().contains(needle) ||
        (e.error?.toLowerCase().contains(needle) ?? false) ||
        (e.loggerName?.toLowerCase().contains(needle) ?? false);
  }

  ConsoleFilter copyWith({
    LogLevel? minLevel,
    Set<LogSource>? sources,
    String? text,
  }) => ConsoleFilter(
    minLevel: minLevel ?? this.minLevel,
    sources: sources ?? this.sources,
    text: text ?? this.text,
  );
}

final class ConsoleView {
  const ConsoleView({
    required this.entries,
    required this.totalCount,
    required this.droppedCount,
    required this.filter,
  });

  /// Entries that pass [filter], oldest first.
  final List<LogEntry> entries;

  /// Entries in the buffer before filtering.
  final int totalCount;
  final int droppedCount;
  final ConsoleFilter filter;
}

final class EvaluationView {
  const EvaluationView({
    required this.expression,
    required this.state,
    this.resultText,
    this.errorText,
  });
  final String expression;
  final EvaluationState state;
  final String? resultText;
  final String? errorText;
}

abstract interface class ConsoleQuery {
  ConsoleView view(SessionId id);

  /// Evaluations of the session, oldest first (at most 100).
  List<EvaluationView> evaluations(SessionId id);

  /// Fires when [view] or [evaluations] of that session may have changed.
  Stream<SessionId> get changes;
}

abstract interface class ConsoleCommands {
  void setFilter(SessionId id, ConsoleFilter filter);
  void clear(SessionId id);

  /// Rejects blank expressions without calling the VM.
  Future<void> evaluate(SessionId id, String expression);

  /// Publishes `SourceLocationRequested` when [frame] has a location.
  void openFrame(SessionId id, StackFrame frame);
}
