import 'dart:async';

import '../../../shared_kernel/domain/clock.dart';
import '../../../shared_kernel/domain/domain_event.dart';
import '../../../shared_kernel/domain/event_bus.dart';
import '../../../shared_kernel/domain/result.dart';
import '../../../shared_kernel/domain/session_id.dart';
import '../../bridge/public.dart';
import '../domain/model/build_mode.dart';
import '../domain/model/debug_session.dart';
import '../domain/model/vm_service_uri.dart';
import 'ports/vm_service_gateway.dart';
import 'read_models/session_view.dart';
import 'read_models/vm_channel.dart';

const maxRetainedDisconnected = 10;

class _Entry {
  _Entry(this.session);
  final DebugSession session;
  VmServiceConnection? connection;
  StreamSubscription<VmIsolateEvent>? isolateSub;
}

typedef _Ready = (VmServiceConnection, VmHandshake, VmIsolateProbe);

/// Owns every [DebugSession]: reacts to the bridge events, runs the handshake
/// through [VmServiceGateway] and keeps the isolate list current.
class SessionService implements SessionsQuery, SessionCommands, VmChannels {
  SessionService({
    required this._gateway,
    required this._clock,
    required this._bus,
    this._handshakeTimeout = const Duration(seconds: 10),
  });

  final VmServiceGateway _gateway;
  final Clock _clock;
  final EventBus _bus;
  final Duration _handshakeTimeout;

  // Oldest first.
  final List<_Entry> _entries = [];
  SessionId? _activeId;
  final _changes = StreamController<SessionsSnapshot>.broadcast();
  final List<StreamSubscription<DomainEvent>> _subs = [];

  // The bus is synchronous and rejects re-entrant publishes, so handlers
  // run in a microtask, outside the dispatch of the event that triggered them.
  void start() {
    _subs
      ..add(
        _bus.on<IdeSessionStarted>().listen(
          (e) => scheduleMicrotask(() => _onStarted(e)),
        ),
      )
      ..add(
        _bus.on<VmServiceUriReceived>().listen(
          (e) => scheduleMicrotask(() => _onUri(e)),
        ),
      )
      ..add(
        _bus.on<IdeSessionEnded>().listen(
          (e) => scheduleMicrotask(() => _onEnded(e)),
        ),
      );
  }

  Future<void> stop() async {
    for (final s in _subs) {
      await s.cancel();
    }
    _subs.clear();
    for (final e in List.of(_entries)) {
      await _disconnect(e);
    }
  }

  @override
  SessionsSnapshot get current => SessionsSnapshot(
    sessions: [for (final e in _entries) _view(e)],
    activeId: _activeId,
  );

  @override
  Stream<SessionsSnapshot> get changes => _changes.stream;

  @override
  VmChannel? channelOf(SessionId id) => _find(id)?.connection;

  @override
  void select(SessionId id) {
    if (_find(id) == null || _activeId == id) return;
    _activeId = id;
    _emit();
  }

  @override
  void remove(SessionId id) {
    final e = _find(id);
    if (e == null || e.session.state != DebugSessionState.disconnected) return;
    _entries.remove(e);
    if (_activeId == id) _activeId = _latestConnected()?.session.sessionId;
    _emit();
  }

  _Entry? _find(SessionId? id) {
    for (final e in _entries) {
      if (e.session.sessionId == id) return e;
    }
    return null;
  }

  _Entry? _latestConnected() {
    for (final e in _entries.reversed) {
      if (e.session.state == DebugSessionState.connected) return e;
    }
    return null;
  }

  void _publish(Iterable<DomainEvent> events) => events.forEach(_bus.publish);

  void _emit() {
    if (!_changes.isClosed) _changes.add(current);
  }

  SessionView _view(_Entry e) {
    final s = e.session;
    return SessionView(
      id: s.sessionId,
      name: s.name,
      workspaceFolder: s.workspaceFolder,
      status: switch (s.state) {
        DebugSessionState.discovered ||
        DebugSessionState.connecting => SessionStatus.connecting,
        DebugSessionState.connected => SessionStatus.connected,
        DebugSessionState.failed => SessionStatus.failed,
        DebugSessionState.disconnected => SessionStatus.disconnected,
      },
      buildMode: s.buildMode,
      protocolVersion: s.protocolVersion,
      failureReason: s.failureReason,
      isolates: s.isolates.values.toList(),
      mainIsolate: s.mainIsolate,
    );
  }

  void _onStarted(IdeSessionStarted e) {
    final id = e.sessionId;
    if (id == null) return;
    final existing = _find(id);
    if (existing != null) {
      // A new IDE session never revives a disconnected one: replace it.
      if (existing.session.state != DebugSessionState.disconnected) return;
      _entries.remove(existing);
    }
    final session = DebugSession(
      sessionId: id,
      name: e.name,
      workspaceFolder: e.workspaceFolder,
    );
    _entries.add(_Entry(session));
    _publish([session.discovered(_clock.now())]);
    _emit();
  }

  Future<void> _onUri(VmServiceUriReceived e) async {
    final entry = _find(e.sessionId);
    if (entry == null) return;
    final session = entry.session;
    if (session.state != DebugSessionState.discovered) return;
    switch (VmServiceUri.parse(e.uri)) {
      case Err(:final error):
        _fail(entry, error);
      case Ok(:final value):
        session.startConnecting(value);
        _emit();
        await _handshake(entry, value);
    }
  }

  void _fail(_Entry entry, String reason) {
    _publish(entry.session.fail(reason, _clock.now()));
    _emit();
  }

  Future<void> _handshake(_Entry entry, VmServiceUri uri) async {
    final session = entry.session;
    final done = Completer<_Ready>();
    final timer = _clock.timer(_handshakeTimeout, () {
      if (!done.isCompleted) {
        done.completeError(
          VmServiceConnectionException(
            'tempo esgotado (${_handshakeTimeout.inSeconds} s)',
          ),
        );
      }
    });
    _connect(uri.value).then(
      (r) {
        if (done.isCompleted) {
          unawaited(r.$1.close()); // arrived after the timeout
        } else {
          done.complete(r);
        }
      },
      onError: (Object err, StackTrace st) {
        if (!done.isCompleted) done.completeError(err, st);
      },
    );
    final _Ready ready;
    try {
      ready = await done.future;
    } on VmServiceConnectionException catch (err) {
      timer.cancel();
      _fail(entry, err.reason);
      return;
    } on Object catch (err) {
      timer.cancel();
      _fail(entry, '$err');
      return;
    }
    timer.cancel();
    final (connection, hs, probe) = ready;
    if (session.state != DebugSessionState.connecting) {
      await connection.close(); // ended while handshaking
      return;
    }
    entry.connection = connection;
    _publish(
      session.connect(
        protocolVersion: hs.protocolVersion,
        isolates: hs.isolates,
        buildMode: probe.debugServiceExtensions
            ? BuildMode.debug
            : BuildMode.profile,
        at: _clock.now(),
      ),
    );
    entry.isolateSub = connection.isolateEvents.listen(
      (ev) => _onIsolateEvent(entry, ev),
    );
    unawaited(connection.closed.then((_) => _disconnect(entry)));
    _activeId ??= session.sessionId;
    _emit();
  }

  Future<_Ready> _connect(String uri) async {
    final (connection, hs) = await _gateway.connect(uri);
    try {
      final main = DebugSession.pickMain(hs.isolates);
      if (main == null) {
        throw const VmServiceConnectionException('nenhum isolate encontrado');
      }
      final probe = await connection.probeIsolate(main.id);
      if (!probe.runnable) {
        throw const VmServiceConnectionException(
          'isolate principal não está executável',
        );
      }
      return (connection, hs, probe);
    } on Object {
      await connection.close();
      rethrow;
    }
  }

  void _onIsolateEvent(_Entry entry, VmIsolateEvent ev) {
    final now = _clock.now();
    final s = entry.session;
    _publish(switch (ev) {
      VmIsolateStarted(:final isolate) => s.isolateStarted(isolate, now),
      VmIsolateExited(:final isolateId) => s.isolateExited(isolateId, now),
      VmIsolateReloaded(:final isolate) => s.isolateReloaded(isolate.id, now),
    });
    _emit();
  }

  void _onEnded(IdeSessionEnded e) {
    final entry = _find(e.sessionId);
    if (entry != null) unawaited(_disconnect(entry));
  }

  Future<void> _disconnect(_Entry entry) async {
    final events = entry.session.disconnect(_clock.now());
    if (events.isEmpty) return;
    final sub = entry.isolateSub;
    final connection = entry.connection;
    entry.isolateSub = null;
    entry.connection = null;
    _publish(events);
    final id = entry.session.sessionId;
    if (_activeId == id) _activeId = _latestConnected()?.session.sessionId;
    _evictOldDisconnected();
    _emit();
    await sub?.cancel();
    await connection?.close();
  }

  void _evictOldDisconnected() {
    final gone = _entries
        .where((e) => e.session.state == DebugSessionState.disconnected)
        .toList();
    for (final e in gone.take(
      (gone.length - maxRetainedDisconnected).clamp(0, gone.length),
    )) {
      _entries.remove(e);
    }
  }
}
