import '../../../../shared_kernel/domain/domain_event.dart';
import '../../../../shared_kernel/domain/isolate_ref.dart';
import '../../../../shared_kernel/domain/session_id.dart';
import '../events/session_events.dart';
import 'build_mode.dart';
import 'vm_service_uri.dart';

enum DebugSessionState {
  discovered,
  connecting,
  connected,
  failed,
  disconnected,
}

/// Aggregate (glossary: Sessão de debug). Every transition returns the events
/// it caused; an illegal transition changes nothing and returns no events.
/// [DebugSessionState.disconnected] is terminal.
final class DebugSession {
  DebugSession({
    required this.sessionId,
    required this.name,
    this.workspaceFolder,
  });

  final SessionId sessionId;
  final String name;
  final String? workspaceFolder;

  DebugSessionState _state = DebugSessionState.discovered;
  VmServiceUri? _uri;
  BuildMode? _buildMode;
  String? _protocolVersion;
  String? _failureReason;
  IsolateRef? _main;
  final Map<String, IsolateRef> _isolates = {};
  // Start order; the fallback main isolate is the first non-system to start.
  final List<String> _order = [];

  DebugSessionState get state => _state;
  VmServiceUri? get uri => _uri;
  BuildMode? get buildMode => _buildMode;
  String? get protocolVersion => _protocolVersion;
  String? get failureReason => _failureReason;
  IsolateRef? get mainIsolate => _main;
  Map<String, IsolateRef> get isolates => Map.unmodifiable(_isolates);

  /// Main isolate = non-system isolate named `main`, else the first one.
  /// [isolates] must hold only non-system isolates, in start order.
  static IsolateRef? pickMain(Iterable<IsolateRef> isolates) {
    for (final i in isolates) {
      if (i.name == 'main') return i;
    }
    return isolates.isEmpty ? null : isolates.first;
  }

  SessionDiscovered discovered(DateTime at) =>
      SessionDiscovered(occurredAt: at, sessionId: sessionId, name: name);

  List<DomainEvent> startConnecting(VmServiceUri uri) {
    if (_state != DebugSessionState.discovered) return const [];
    _uri = uri;
    _state = DebugSessionState.connecting;
    return const [];
  }

  List<DomainEvent> fail(String reason, DateTime at) {
    if (_state != DebugSessionState.discovered &&
        _state != DebugSessionState.connecting) {
      return const [];
    }
    _state = DebugSessionState.failed;
    _failureReason = reason;
    return [
      SessionConnectionFailed(
        occurredAt: at,
        sessionId: sessionId,
        reason: reason,
      ),
    ];
  }

  /// [isolates] must be non-empty (the caller fails the session otherwise).
  List<DomainEvent> connect({
    required String protocolVersion,
    required List<IsolateRef> isolates,
    required BuildMode buildMode,
    required DateTime at,
  }) {
    final main = pickMain(isolates);
    if (_state != DebugSessionState.connecting || main == null) return const [];
    _state = DebugSessionState.connected;
    _protocolVersion = protocolVersion;
    _buildMode = buildMode;
    for (final i in isolates) {
      _isolates[i.id] = i;
      _order.add(i.id);
    }
    _main = main;
    return [
      SessionConnected(
        occurredAt: at,
        sessionId: sessionId,
        buildMode: buildMode,
        mainIsolate: main,
      ),
    ];
  }

  List<DomainEvent> isolateStarted(IsolateRef isolate, DateTime at) {
    if (_state != DebugSessionState.connected ||
        _isolates.containsKey(isolate.id)) {
      return const [];
    }
    _isolates[isolate.id] = isolate;
    _order.add(isolate.id);
    final events = <DomainEvent>[
      IsolateStarted(occurredAt: at, sessionId: sessionId, isolate: isolate),
    ];
    final previous = _main;
    if (previous == null ||
        (isolate.name == 'main' && previous.name != 'main')) {
      _main = isolate;
      events.add(
        MainIsolateChanged(
          occurredAt: at,
          sessionId: sessionId,
          previous: previous,
          current: isolate,
        ),
      );
    }
    return events;
  }

  List<DomainEvent> isolateExited(String isolateId, DateTime at) {
    if (_state != DebugSessionState.connected) return const [];
    final gone = _isolates.remove(isolateId);
    if (gone == null) return const [];
    _order.remove(isolateId);
    final events = <DomainEvent>[
      IsolateExited(occurredAt: at, sessionId: sessionId, isolate: gone),
    ];
    if (_main?.id == isolateId) {
      // No main until the restarted isolate shows up; no event for "none".
      _main = pickMain([for (final id in _order) _isolates[id]!]);
      final current = _main;
      if (current != null) {
        events.add(
          MainIsolateChanged(
            occurredAt: at,
            sessionId: sessionId,
            previous: gone,
            current: current,
          ),
        );
      }
    }
    return events;
  }

  List<DomainEvent> isolateReloaded(String isolateId, DateTime at) {
    final isolate = _isolates[isolateId];
    if (_state != DebugSessionState.connected || isolate == null) {
      return const [];
    }
    return [
      IsolateReloaded(occurredAt: at, sessionId: sessionId, isolate: isolate),
    ];
  }

  List<DomainEvent> disconnect(DateTime at) {
    if (_state == DebugSessionState.disconnected) return const [];
    _state = DebugSessionState.disconnected;
    return [SessionDisconnected(occurredAt: at, sessionId: sessionId)];
  }
}
