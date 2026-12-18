import 'dart:async';

import 'package:flask_macos/src/contexts/bridge/public.dart';
import 'package:flask_macos/src/contexts/session/application/ports/vm_service_gateway.dart';
import 'package:flask_macos/src/contexts/session/application/session_service.dart';
import 'package:flask_macos/src/contexts/session/public.dart';
import 'package:flask_macos/src/shared_kernel/domain/clock.dart';
import 'package:flask_macos/src/shared_kernel/domain/domain_event.dart';
import 'package:flask_macos/src/shared_kernel/domain/event_bus.dart';
import 'package:flask_macos/src/shared_kernel/domain/isolate_ref.dart';
import 'package:flask_macos/src/shared_kernel/domain/session_id.dart';
import 'package:flutter_test/flutter_test.dart';

class FakeTimer implements Timer {
  FakeTimer(this.at, this.cb);
  final Duration at;
  final void Function() cb;
  bool cancelled = false;
  @override
  void cancel() => cancelled = true;
  @override
  bool get isActive => !cancelled;
  @override
  int get tick => 0;
}

class FakeClock implements Clock {
  Duration elapsed = Duration.zero;
  final timers = <FakeTimer>[];
  @override
  DateTime now() => DateTime(2026);
  @override
  Timer timer(Duration d, void Function() cb) {
    final t = FakeTimer(elapsed + d, cb);
    timers.add(t);
    return t;
  }

  void advance(Duration d) {
    elapsed += d;
    for (final t in List.of(timers)) {
      if (!t.cancelled && t.at <= elapsed) {
        t.cancelled = true;
        t.cb();
      }
    }
  }
}

class FakeConnection implements VmServiceConnection {
  final events = StreamController<VmIsolateEvent>.broadcast();
  final closedCompleter = Completer<void>();
  bool debug = true;
  bool closeCalled = false;
  @override
  Stream<VmIsolateEvent> get isolateEvents => events.stream;
  @override
  Future<void> get closed => closedCompleter.future;
  @override
  Future<VmIsolateProbe> probeIsolate(String isolateId) async =>
      VmIsolateProbe(runnable: true, debugServiceExtensions: debug);
  @override
  Future<void> listenStream(String stream) async {}
  @override
  Stream<Map<String, Object?>> streamEvents(String stream) =>
      const Stream.empty();
  @override
  Future<Map<String, Object?>> call(
    String method, [
    Map<String, Object?> params = const {},
  ]) async => const {};
  @override
  Future<void> close() async {
    closeCalled = true;
    if (!closedCompleter.isCompleted) closedCompleter.complete();
  }
}

class FakeGateway implements VmServiceGateway {
  final connections = <FakeConnection>[];
  final uris = <String>[];
  Completer<void>? hang;
  Object? error;
  List<IsolateRef> isolates = const [IsolateRef(id: 'i1', name: 'main')];
  bool debug = true;

  @override
  Future<(VmServiceConnection, VmHandshake)> connect(String uri) async {
    uris.add(uri);
    await hang?.future;
    if (error != null) throw error!;
    final c = FakeConnection()..debug = debug;
    connections.add(c);
    return (c, VmHandshake(protocolVersion: '4.16', isolates: isolates));
  }
}

const _a = SessionId('a');
const _b = SessionId('b');
const _uri = 'http://127.0.0.1:5000/abc=/';

void main() {
  late FakeClock clock;
  late EventBus bus;
  late FakeGateway gateway;
  late SessionService service;
  late List<DomainEvent> events;

  setUp(() {
    clock = FakeClock();
    bus = EventBus();
    gateway = FakeGateway();
    events = [];
    bus.on<DomainEvent>().listen((e) {
      if (e is! IdeSessionStarted &&
          e is! VmServiceUriReceived &&
          e is! IdeSessionEnded) {
        events.add(e);
      }
    });
    service = SessionService(gateway: gateway, clock: clock, bus: bus)..start();
  });

  Future<void> pump() => Future<void>.delayed(Duration.zero);

  void start(SessionId id) => bus.publish(
    IdeSessionStarted(
      occurredAt: DateTime(2026),
      sessionId: id,
      name: 'app $id',
    ),
  );
  void uri(SessionId id, [String u = _uri]) => bus.publish(
    VmServiceUriReceived(occurredAt: DateTime(2026), sessionId: id, uri: u),
  );
  void end(SessionId id) =>
      bus.publish(IdeSessionEnded(occurredAt: DateTime(2026), sessionId: id));
  Future<void> connect(SessionId id) async {
    start(id);
    uri(id);
    await pump();
  }

  SessionView view(SessionId id) =>
      service.current.sessions.firstWhere((s) => s.id == id);
  Iterable<Type> types() => events.map((e) => e.runtimeType);

  test('SPEC-0002 CA-01: host nao local vai para Failed com motivo', () async {
    start(_a);
    uri(_a, 'http://192.168.0.10:5000/abc=/');
    await pump();
    expect(view(_a).status, SessionStatus.failed);
    expect(view(_a).failureReason, 'host não local');
    expect(gateway.uris, isEmpty);
    expect(events.last, isA<SessionConnectionFailed>());
  });

  test('SPEC-0002 CA-02: conecta na URI normalizada', () async {
    await connect(_a);
    expect(gateway.uris.single, 'ws://127.0.0.1:5000/abc=/ws');
    expect(view(_a).status, SessionStatus.connected);
    expect(types(), containsAllInOrder([SessionDiscovered, SessionConnected]));
  });

  test('SPEC-0002 CA-03: conectada em debug com isolate main', () async {
    await connect(_a);
    expect(view(_a).buildMode, BuildMode.debug);
    expect(view(_a).mainIsolate?.name, 'main');
    expect(view(_a).protocolVersion, '4.16');
  });

  test('SPEC-0002 CA-04: sem extensoes de debug o modo e profile', () async {
    gateway.debug = false;
    await connect(_a);
    expect(view(_a).buildMode, BuildMode.profile);
  });

  test(
    'SPEC-0002 CA-05: handshake sem resposta falha apos o timeout',
    () async {
      gateway.hang = Completer();
      start(_a);
      uri(_a);
      await pump();
      expect(view(_a).status, SessionStatus.connecting);
      clock.advance(const Duration(seconds: 9));
      await pump();
      expect(view(_a).status, SessionStatus.connecting);
      clock.advance(const Duration(seconds: 1));
      await pump();
      expect(view(_a).status, SessionStatus.failed);
      expect(view(_a).failureReason, contains('tempo esgotado'));
      // Late arrival closes the connection and does not resurrect the session.
      gateway.hang!.complete();
      await pump();
      expect(gateway.connections.single.closeCalled, isTrue);
      expect(view(_a).status, SessionStatus.failed);
    },
  );

  test('SPEC-0002 CA-05: erro de conexao vira Failed com o motivo', () async {
    gateway.error = const VmServiceConnectionException('recusada');
    await connect(_a);
    expect(view(_a).status, SessionStatus.failed);
    expect(view(_a).failureReason, 'recusada');
  });

  test('SPEC-0002 CA-06: hot restart nao desconecta', () async {
    await connect(_a);
    events.clear();
    final c = gateway.connections.single;
    c.events
      ..add(const VmIsolateExited('i1'))
      ..add(const VmIsolateStarted(IsolateRef(id: 'i2', name: 'main')));
    await pump();
    expect(types(), [IsolateExited, IsolateStarted, MainIsolateChanged]);
    expect(view(_a).status, SessionStatus.connected);
    expect(view(_a).mainIsolate?.id, 'i2');
    expect(view(_a).isolates.map((i) => i.id), ['i2']);
  });

  test('SPEC-0002 CA-07: hot reload emite IsolateReloaded', () async {
    await connect(_a);
    events.clear();
    gateway.connections.single.events.add(
      const VmIsolateReloaded(IsolateRef(id: 'i1', name: 'main')),
    );
    await pump();
    expect(types(), [IsolateReloaded]);
  });

  test(
    'SPEC-0002 CA-08: IdeSessionEnded desconecta e fecha o socket',
    () async {
      await connect(_a);
      end(_a);
      await pump();
      expect(view(_a).status, SessionStatus.disconnected);
      expect(gateway.connections.single.closeCalled, isTrue);
      expect(types().last, SessionDisconnected);
    },
  );

  test(
    'SPEC-0002 CA-08: socket fechado pelo app desconecta a sessao',
    () async {
      await connect(_a);
      gateway.connections.single.closedCompleter.complete();
      await pump();
      expect(view(_a).status, SessionStatus.disconnected);
    },
  );

  test(
    'SPEC-0002 CA-08: sessao desconectada nao volta a outro estado',
    () async {
      await connect(_a);
      end(_a);
      await pump();
      uri(_a);
      gateway.connections.single.events.add(
        const VmIsolateStarted(IsolateRef(id: 'x', name: 'x')),
      );
      await pump();
      expect(view(_a).status, SessionStatus.disconnected);
      expect(gateway.uris, hasLength(1));
    },
  );

  test(
    'SPEC-0002 CA-08: fim da sessao durante o handshake fecha a conexao',
    () async {
      gateway.hang = Completer();
      start(_a);
      uri(_a);
      await pump();
      end(_a);
      gateway.hang!.complete();
      await pump();
      expect(view(_a).status, SessionStatus.disconnected);
      expect(gateway.connections.single.closeCalled, isTrue);
    },
  );

  test('SPEC-0002 CA-09: ao desconectar a ativa, a outra vira ativa', () async {
    await connect(_a);
    await connect(_b);
    expect(service.current.activeId, _a);
    end(_a);
    await pump();
    expect(service.current.activeId, _b);
    end(_b);
    await pump();
    expect(service.current.activeId, isNull);
  });

  test('SPEC-0002 CA-09: select troca a ativa', () async {
    await connect(_a);
    await connect(_b);
    service.select(_b);
    expect(service.current.activeId, _b);
  });

  test('SPEC-0002 CA-12: retem so as 10 desconectadas mais recentes', () async {
    for (var i = 0; i < 11; i++) {
      final id = SessionId('s$i');
      await connect(id);
      end(id);
      await pump();
    }
    final ids = service.current.sessions.map((s) => s.id.value).toList();
    expect(ids, hasLength(10));
    expect(ids, isNot(contains('s0')));
    expect(ids, contains('s10'));
  });

  test('SPEC-0002 CA-12: remove so apaga sessao desconectada', () async {
    await connect(_a);
    service.remove(_a);
    expect(service.current.sessions, hasLength(1));
    end(_a);
    await pump();
    service.remove(_a);
    expect(service.current.sessions, isEmpty);
  });
}
