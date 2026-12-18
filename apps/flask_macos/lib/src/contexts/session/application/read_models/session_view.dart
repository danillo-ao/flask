import '../../../../shared_kernel/domain/isolate_ref.dart';
import '../../../../shared_kernel/domain/session_id.dart';
import '../../domain/model/build_mode.dart';

/// `discovered` is shown as `connecting` by the UI.
enum SessionStatus { connecting, connected, failed, disconnected }

final class SessionView {
  const SessionView({
    required this.id,
    required this.name,
    required this.status,
    this.workspaceFolder,
    this.buildMode,
    this.protocolVersion,
    this.failureReason,
    this.isolates = const [],
    this.mainIsolate,
  });
  final SessionId id;
  final String name;
  final String? workspaceFolder;
  final SessionStatus status;
  final BuildMode? buildMode;
  final String? protocolVersion;
  final String? failureReason;
  final List<IsolateRef> isolates;
  final IsolateRef? mainIsolate;
}

final class SessionsSnapshot {
  const SessionsSnapshot({this.sessions = const [], this.activeId});

  /// Oldest first.
  final List<SessionView> sessions;
  final SessionId? activeId;
}

/// What the presentation layer observes.
abstract interface class SessionsQuery {
  SessionsSnapshot get current;
  Stream<SessionsSnapshot> get changes;
}

/// What the presentation layer can ask for.
abstract interface class SessionCommands {
  void select(SessionId id);

  /// Only for `disconnected` sessions; no-op otherwise.
  void remove(SessionId id);
}
