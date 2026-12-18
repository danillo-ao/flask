import 'session_id.dart';

abstract base class DomainEvent {
  const DomainEvent({required this.occurredAt, this.sessionId});
  final DateTime occurredAt;
  final SessionId? sessionId;
}
