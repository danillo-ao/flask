import '../../../../shared_kernel/domain/domain_event.dart';
import '../../../../shared_kernel/domain/session_id.dart';
import '../../../../shared_kernel/domain/source_location.dart';

final class IdeLinkEstablished extends DomainEvent {
  const IdeLinkEstablished({required super.occurredAt, required this.linkId});
  final String linkId;
}

final class IdeLinkLost extends DomainEvent {
  const IdeLinkLost({required super.occurredAt, required this.linkId});
  final String linkId;
}

final class IdeSessionStarted extends DomainEvent {
  const IdeSessionStarted({
    required super.occurredAt,
    required SessionId sessionId,
    required this.name,
    this.workspaceFolder,
  }) : super(sessionId: sessionId);
  final String name;
  final String? workspaceFolder;
}

final class VmServiceUriReceived extends DomainEvent {
  const VmServiceUriReceived({
    required super.occurredAt,
    required SessionId sessionId,
    required this.uri,
  }) : super(sessionId: sessionId);
  final String uri;
}

final class IdeSessionEnded extends DomainEvent {
  const IdeSessionEnded({
    required super.occurredAt,
    required SessionId sessionId,
  }) : super(sessionId: sessionId);
}

/// Published by any context; Bridge opens it in the IDE window that owns the session.
final class SourceLocationRequested extends DomainEvent {
  const SourceLocationRequested({
    required super.occurredAt,
    required SessionId sessionId,
    required this.location,
  }) : super(sessionId: sessionId);
  final SourceLocation location;
}
