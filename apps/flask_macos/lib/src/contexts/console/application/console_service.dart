import 'dart:async';

import '../../../shared_kernel/domain/clock.dart';
import '../../../shared_kernel/domain/domain_event.dart';
import '../../../shared_kernel/domain/event_bus.dart';
import '../../../shared_kernel/domain/isolate_ref.dart';
import '../../../shared_kernel/domain/result.dart';
import '../../../shared_kernel/domain/session_id.dart';
import '../../bridge/public.dart';
import '../../session/public.dart';
import '../domain/model/console_log.dart';
import '../domain/model/evaluation.dart';
import 'ports/console_gateway.dart';
import 'read_models/console_view.dart';

const maxEvaluationHistory = 100;

class _Console {
  _Console(SessionId id, this.main) : log = ConsoleLog(id);
  final ConsoleLog log;
  IsolateRef main;
  ConsoleFilter filter = const ConsoleFilter();
  final evaluations = <Evaluation>[];
  StreamSubscription<Object?>? collecting;
}

/// Collects the app output of each connected session and evaluates
/// expressions (SPEC-0003).
class ConsoleService implements ConsoleQuery, ConsoleCommands {
  ConsoleService({
    required this._gateway,
    required this._clock,
    required this._bus,
  });

  final ConsoleGateway _gateway;
  final Clock _clock;
  final EventBus _bus;

  // shortcut: consoles of ended sessions stay until exit (max 20 000 entries
  // each); drop them when Session publishes an eviction event.
  final _consoles = <SessionId, _Console>{};
  final _changes = StreamController<SessionId>.broadcast();
  final _subs = <StreamSubscription<DomainEvent>>[];

  // The bus is synchronous and rejects re-entrant publishes: handlers run in
  // a microtask, outside the dispatch of the event that triggered them.
  void start() {
    _subs
      ..add(
        _bus.on<SessionConnected>().listen(
          (e) => scheduleMicrotask(() => _onConnected(e)),
        ),
      )
      ..add(
        _bus.on<MainIsolateChanged>().listen((e) {
          final c = _consoles[e.sessionId];
          if (c != null) c.main = e.current;
        }),
      )
      ..add(
        _bus.on<SessionDisconnected>().listen((e) {
          final c = _consoles[e.sessionId];
          final sub = c?.collecting;
          c?.collecting = null;
          if (sub != null) unawaited(sub.cancel());
        }),
      );
  }

  Future<void> stop() async {
    for (final s in _subs) {
      await s.cancel();
    }
    _subs.clear();
    for (final c in _consoles.values) {
      await c.collecting?.cancel();
    }
  }

  void _onConnected(SessionConnected e) {
    final id = e.sessionId;
    if (id == null || _consoles.containsKey(id)) return;
    final console = _consoles[id] = _Console(id, e.mainIsolate);
    console.collecting = _gateway
        .collect(id, mainIsolateName: () => console.main.name)
        .listen((record) {
          _bus.publish(console.log.append(record, _clock.now()));
          _notify(id);
        }, onError: (Object _) {});
    _notify(id);
  }

  void _notify(SessionId id) {
    if (!_changes.isClosed) _changes.add(id);
  }

  @override
  Stream<SessionId> get changes => _changes.stream;

  @override
  ConsoleView view(SessionId id) {
    final c = _consoles[id];
    if (c == null) {
      return const ConsoleView(
        entries: [],
        totalCount: 0,
        droppedCount: 0,
        filter: ConsoleFilter(),
      );
    }
    return ConsoleView(
      entries: c.log.view.where(c.filter.matches).toList(growable: false),
      totalCount: c.log.length,
      droppedCount: c.log.droppedCount,
      filter: c.filter,
    );
  }

  @override
  List<EvaluationView> evaluations(SessionId id) => [
    for (final e in _consoles[id]?.evaluations ?? const <Evaluation>[])
      EvaluationView(
        expression: e.expression,
        state: e.state,
        resultText: e.resultText,
        errorText: e.errorText,
      ),
  ];

  @override
  void setFilter(SessionId id, ConsoleFilter filter) {
    final c = _consoles[id];
    if (c == null) return;
    c.filter = filter;
    _notify(id);
  }

  @override
  void clear(SessionId id) {
    final c = _consoles[id];
    if (c == null) return;
    _bus.publish(c.log.clear(_clock.now()));
    _notify(id);
  }

  @override
  Future<void> evaluate(SessionId id, String expression) async {
    final c = _consoles[id];
    if (c == null) return;
    final Evaluation evaluation;
    switch (Evaluation.start(expression)) {
      case Err():
        return;
      case Ok(:final value):
        evaluation = value;
    }
    c.evaluations.add(evaluation);
    if (c.evaluations.length > maxEvaluationHistory) c.evaluations.removeAt(0);
    _notify(id);
    final outcome = await _gateway.evaluate(
      id,
      c.main.id,
      evaluation.expression,
    );
    switch (outcome) {
      case EvaluationSucceeded(:final text):
        evaluation.succeed(text);
      case EvaluationFailed(:final text):
        evaluation.fail(text);
    }
    _notify(id);
  }

  @override
  void openFrame(SessionId id, StackFrame frame) {
    final location = frame.location;
    if (location == null) return;
    _bus.publish(
      SourceLocationRequested(
        occurredAt: _clock.now(),
        sessionId: id,
        location: location,
      ),
    );
  }
}
