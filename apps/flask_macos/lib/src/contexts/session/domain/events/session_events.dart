import '../../../../shared_kernel/domain/domain_event.dart';
import '../../../../shared_kernel/domain/isolate_ref.dart';
import '../../../../shared_kernel/domain/session_id.dart';
import '../model/build_mode.dart';

final class SessionDiscovered extends DomainEvent {
  const SessionDiscovered({
    required super.occurredAt,
    required SessionId sessionId,
    required this.name,
  }) : super(sessionId: sessionId);
  final String name;
}

final class SessionConnected extends DomainEvent {
  const SessionConnected({
    required super.occurredAt,
    required SessionId sessionId,
    required this.buildMode,
    required this.mainIsolate,
  }) : super(sessionId: sessionId);
  final BuildMode buildMode;
  final IsolateRef mainIsolate;
}

final class SessionConnectionFailed extends DomainEvent {
  const SessionConnectionFailed({
    required super.occurredAt,
    required SessionId sessionId,
    required this.reason,
  }) : super(sessionId: sessionId);
  final String reason;
}

final class IsolateStarted extends DomainEvent {
  const IsolateStarted({
    required super.occurredAt,
    required SessionId sessionId,
    required this.isolate,
  }) : super(sessionId: sessionId);
  final IsolateRef isolate;
}

final class IsolateExited extends DomainEvent {
  const IsolateExited({
    required super.occurredAt,
    required SessionId sessionId,
    required this.isolate,
  }) : super(sessionId: sessionId);
  final IsolateRef isolate;
}

final class IsolateReloaded extends DomainEvent {
  const IsolateReloaded({
    required super.occurredAt,
    required SessionId sessionId,
    required this.isolate,
  }) : super(sessionId: sessionId);
  final IsolateRef isolate;
}

final class MainIsolateChanged extends DomainEvent {
  const MainIsolateChanged({
    required super.occurredAt,
    required SessionId sessionId,
    required this.current,
    this.previous,
  }) : super(sessionId: sessionId);
  final IsolateRef? previous;
  final IsolateRef current;
}

final class SessionDisconnected extends DomainEvent {
  const SessionDisconnected({
    required super.occurredAt,
    required SessionId sessionId,
  }) : super(sessionId: sessionId);
}
