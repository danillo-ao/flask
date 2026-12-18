import '../../../../shared_kernel/domain/domain_event.dart';
import '../../../../shared_kernel/domain/session_id.dart';
import '../model/log_entry.dart';

final class LogEntryAppended extends DomainEvent {
  const LogEntryAppended({
    required super.occurredAt,
    required SessionId sessionId,
    required this.entry,
  }) : super(sessionId: sessionId);
  final LogEntry entry;
}

final class ConsoleCleared extends DomainEvent {
  const ConsoleCleared({
    required super.occurredAt,
    required SessionId sessionId,
  }) : super(sessionId: sessionId);
}
