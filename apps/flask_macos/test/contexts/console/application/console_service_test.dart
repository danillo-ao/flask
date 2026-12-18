import 'dart:async';

import 'package:flask_macos/src/contexts/bridge/public.dart';
import 'package:flask_macos/src/contexts/console/application/console_service.dart';
import 'package:flask_macos/src/contexts/console/application/ports/console_gateway.dart';
import 'package:flask_macos/src/contexts/console/application/read_models/console_view.dart';
import 'package:flask_macos/src/contexts/console/domain/model/log_entry.dart';
import 'package:flask_macos/src/contexts/console/public.dart';
import 'package:flask_macos/src/contexts/session/public.dart';
import 'package:flask_macos/src/shared_kernel/domain/clock.dart';
import 'package:flask_macos/src/shared_kernel/domain/event_bus.dart';
import 'package:flask_macos/src/shared_kernel/domain/isolate_ref.dart';
import 'package:flask_macos/src/shared_kernel/domain/session_id.dart';
import 'package:flask_macos/src/shared_kernel/domain/source_location.dart';
import 'package:flutter_test/flutter_test.dart';

class _Clock implements Clock {
  @override
  DateTime now() => DateTime(2026);
  @override
  Timer timer(Duration d, void Function() cb) => Timer(d, cb);
}

class _Gateway implements ConsoleGateway {
  final out = StreamController<LogRecord>.broadcast();
  final evaluated = <String>[];
  final isolates = <String>[];
  EvaluationOutcome outcome = const EvaluationSucceeded('2');

  @override
  Stream<LogRecord> collect(
    SessionId id, {
    required String Function() mainIsolateName,
  }) => out.stream;

  @override
  Future<EvaluationOutcome> evaluate(
    SessionId id,
    String isolateId,
    String expression,
  ) async {
    evaluated.add(expression);
    isolates.add(isolateId);
    return outcome;
  }
}

LogRecord rec(String m, {LogLevel level = LogLevel.info}) => LogRecord(
  timestamp: DateTime(2026),
  isolate: 'main',
  source: LogSource.stdout,
  level: level,
  message: m,
);

Future<void> flush() => Future<void>.delayed(Duration.zero);

void main() {
  const id = SessionId('s1');
  late _Gateway gateway;
  late EventBus bus;
  late ConsoleService service;

  setUp(() async {
    gateway = _Gateway();
    bus = EventBus();
    service = ConsoleService(gateway: gateway, clock: _Clock(), bus: bus)
      ..start();
    bus.publish(
      SessionConnected(
        occurredAt: DateTime(2026),
        sessionId: id,
        buildMode: BuildMode.debug,
        mainIsolate: const IsolateRef(id: 'i1', name: 'main'),
      ),
    );
    await flush();
  });

  test('SPEC-0003 CA-02: two lines become consecutive sequences', () async {
    gateway.out
      ..add(rec('a'))
      ..add(rec('b'));
    await flush();
    final e = service.view(id).entries;
    expect(e.map((x) => x.message), ['a', 'b']);
    expect(e[1].sequence, e[0].sequence + 1);
  });

  test('SPEC-0003 CA-08: min level filter hides info and restores', () async {
    gateway.out
      ..add(rec('i'))
      ..add(rec('w', level: LogLevel.warning));
    await flush();
    service.setFilter(id, const ConsoleFilter(minLevel: LogLevel.warning));
    expect(service.view(id).entries.map((x) => x.message), ['w']);
    expect(service.view(id).totalCount, 2);
    service.setFilter(id, const ConsoleFilter());
    expect(service.view(id).entries, hasLength(2));
  });

  test('SPEC-0003 CA-08: text and source filters', () async {
    gateway.out
      ..add(rec('Hello'))
      ..add(rec('bye'));
    await flush();
    service.setFilter(id, const ConsoleFilter(text: 'HEL'));
    expect(service.view(id).entries.single.message, 'Hello');
    service.setFilter(id, const ConsoleFilter(sources: {LogSource.stderr}));
    expect(service.view(id).entries, isEmpty);
  });

  test('SPEC-0003 CA-12: clear, then new entries keep arriving', () async {
    gateway.out.add(rec('a'));
    await flush();
    final cleared = bus.on<ConsoleCleared>().first;
    service.clear(id);
    await cleared;
    expect(service.view(id).entries, isEmpty);
    gateway.out.add(rec('b'));
    await flush();
    expect(service.view(id).entries.single.message, 'b');
  });

  test('SPEC-0003 CA-09: evaluation succeeds with the result text', () async {
    await service.evaluate(id, '1 + 1');
    final e = service.evaluations(id).single;
    expect(e.state, EvaluationState.succeeded);
    expect(e.resultText, '2');
  });

  test('SPEC-0003 CA-10: compiler error makes the evaluation fail', () async {
    gateway.outcome = const EvaluationFailed("Undefined name 'naoExiste'.");
    await service.evaluate(id, 'naoExiste');
    final e = service.evaluations(id).single;
    expect(e.state, EvaluationState.failed);
    expect(e.errorText, contains('naoExiste'));
  });

  test('SPEC-0003 CA-11: blank expression never reaches the VM', () async {
    await service.evaluate(id, '   ');
    expect(gateway.evaluated, isEmpty);
    expect(service.evaluations(id), isEmpty);
  });

  test('evaluation history keeps at most 100 items', () async {
    for (var i = 0; i < maxEvaluationHistory + 5; i++) {
      await service.evaluate(id, '$i');
    }
    expect(service.evaluations(id), hasLength(maxEvaluationHistory));
    expect(service.evaluations(id).first.expression, '5');
  });

  test(
    'SPEC-0003 CA-06: clicking a frame publishes SourceLocationRequested',
    () async {
      final requested = bus.on<SourceLocationRequested>().first;
      service.openFrame(
        id,
        const StackFrame(
          '#0 main (package:sample_app/main.dart:42:7)',
          SourceLocation(
            uri: 'package:sample_app/main.dart',
            line: 42,
            column: 7,
          ),
        ),
      );
      final e = await requested;
      expect(e.sessionId, id);
      expect(e.location.line, 42);
      expect(e.location.column, 7);
    },
  );

  test('a frame without location publishes nothing', () async {
    var published = false;
    bus.on<SourceLocationRequested>().listen((_) => published = true);
    service.openFrame(id, const StackFrame('<asynchronous suspension>'));
    await flush();
    expect(published, isFalse);
  });

  test('main isolate change retargets the evaluation', () async {
    bus.publish(
      MainIsolateChanged(
        occurredAt: DateTime(2026),
        sessionId: id,
        current: const IsolateRef(id: 'i2', name: 'main'),
      ),
    );
    await service.evaluate(id, '1');
    expect(gateway.isolates, ['i2']);
  });
}
