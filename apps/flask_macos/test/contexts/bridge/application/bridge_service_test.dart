import 'dart:async';

import 'package:flask_macos/src/contexts/bridge/application/bridge_service.dart';
import 'package:flask_macos/src/contexts/bridge/application/ports/bridge_transport.dart';
import 'package:flask_macos/src/contexts/bridge/application/ports/discovery_file_store.dart';
import 'package:flask_macos/src/contexts/bridge/application/ports/token_generator.dart';
import 'package:flask_macos/src/contexts/bridge/application/read_models/bridge_status.dart';
import 'package:flask_macos/src/contexts/bridge/public.dart';
import 'package:flask_macos/src/shared_kernel/domain/clock.dart';
import 'package:flask_macos/src/shared_kernel/domain/domain_event.dart';
import 'package:flask_macos/src/shared_kernel/domain/event_bus.dart';
import 'package:flask_macos/src/shared_kernel/domain/session_id.dart';
import 'package:flask_macos/src/shared_kernel/domain/source_location.dart';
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

class FakeChannel implements BridgeChannel {
  final _in = StreamController<JsonObject>();
  final sent = <JsonObject>[];
  bool closed = false;
  @override
  Stream<JsonObject> get messages => _in.stream;
  @override
  void send(JsonObject message) => sent.add(message);
  @override
  Future<void> close() async {
    if (closed) return;
    closed = true;
    await _in.close();
  }

  void receive(JsonObject m) => _in.add(m);
  Future<void> drop() => close();

  JsonObject get last => sent.last;
  List<JsonObject> requests(String method) =>
      sent.where((m) => m['method'] == method).toList();
}

class FakeTransport implements BridgeTransport {
  final _incoming = StreamController<BridgeChannel>();
  bool started = false;
  bool stopped = false;
  @override
  Future<int> start() async {
    started = true;
    return 5555;
  }

  @override
  Stream<BridgeChannel> get incoming => _incoming.stream;
  @override
  Future<void> stop() async => stopped = true;
  void accept(BridgeChannel c) => _incoming.add(c);
}

class FakeDiscovery implements DiscoveryFileStore {
  Map<String, Object?>? published;
  bool retired = false;
  @override
  Future<void> publish({
    required int protocolVersion,
    required int port,
    required String token,
  }) async {
    published = {
      'protocolVersion': protocolVersion,
      'port': port,
      'token': token,
    };
  }

  @override
  Future<void> retire() async => retired = true;
}

class FakeTokens implements TokenGenerator {
  @override
  String generate() => 'secret-token';
}

Future<void> pump() => Future<void>.delayed(Duration.zero);

JsonObject hello({String token = 'secret-token', int version = 1}) => {
  'jsonrpc': '2.0',
  'id': 1,
  'method': 'bridge.hello',
  'params': {
    'token': token,
    'protocolVersion': version,
    'ide': {'name': 'VS Code', 'version': '1.0'},
    'workspaceFolders': ['file:///w'],
  },
};

void main() {
  late FakeTransport transport;
  late FakeDiscovery discovery;
  late FakeClock clock;
  late EventBus bus;
  late BridgeService service;
  late List<DomainEvent> events;

  setUp(() async {
    transport = FakeTransport();
    discovery = FakeDiscovery();
    clock = FakeClock();
    bus = EventBus();
    events = [];
    bus.on<DomainEvent>().listen(events.add);
    service = BridgeService(
      transport: transport,
      discovery: discovery,
      tokens: FakeTokens(),
      clock: clock,
      bus: bus,
      flaskVersion: '0.1.0',
    );
    await service.start();
  });

  /// Connects a channel; answers ide.listSessions with [sessions].
  Future<FakeChannel> connect([List<JsonObject> sessions = const []]) async {
    final c = FakeChannel();
    transport.accept(c);
    await pump();
    c.receive(hello());
    await pump();
    final req = c.requests('ide.listSessions').single;
    c.receive({
      'jsonrpc': '2.0',
      'id': req['id'],
      'result': {'sessions': sessions},
    });
    await pump();
    return c;
  }

  JsonObject started(String id, [String name = 'app']) => {
    'jsonrpc': '2.0',
    'method': 'session.started',
    'params': {'sessionId': id, 'name': name},
  };

  test('SPEC-0001 CA-01: start publishes port, token and protocolVersion', () {
    expect(discovery.published, {
      'protocolVersion': 1,
      'port': 5555,
      'token': 'secret-token',
    });
  });

  test('SPEC-0001 CA-02: stop retires the discovery file', () async {
    await service.stop();
    expect(discovery.retired, isTrue);
    expect(transport.stopped, isTrue);
  });

  test(
    'SPEC-0001 CA-03: wrong token gets -32001 and the channel closes',
    () async {
      final c = FakeChannel();
      transport.accept(c);
      await pump();
      c.receive(hello(token: 'bad'));
      await pump();
      expect((c.last['error']! as Map)['code'], -32001);
      expect(c.closed, isTrue);
      expect(events.whereType<IdeLinkEstablished>(), isEmpty);
    },
  );

  test(
    'SPEC-0001 CA-03: first message other than hello closes the channel',
    () async {
      final c = FakeChannel();
      transport.accept(c);
      await pump();
      c.receive(started('1'));
      await pump();
      expect(c.closed, isTrue);
    },
  );

  test('SPEC-0001 CA-04: no hello within 5 s closes the channel', () async {
    final c = FakeChannel();
    transport.accept(c);
    await pump();
    clock.advance(const Duration(seconds: 4));
    expect(c.closed, isFalse);
    clock.advance(const Duration(seconds: 1));
    await pump();
    expect(c.closed, isTrue);
  });

  test(
    'SPEC-0001 CA-05: older client gets -32002 and extensionOutdated',
    () async {
      final c = FakeChannel();
      transport.accept(c);
      await pump();
      c.receive(hello(version: 0));
      await pump();
      expect((c.last['error']! as Map)['code'], -32002);
      expect(c.closed, isTrue);
      expect(
        service.current.versionIssue,
        BridgeVersionIssue.extensionOutdated,
      );
    },
  );

  test('SPEC-0001 CA-05: newer client sets flaskOutdated', () async {
    final c = FakeChannel();
    transport.accept(c);
    await pump();
    c.receive(hello(version: 2));
    await pump();
    expect(service.current.versionIssue, BridgeVersionIssue.flaskOutdated);
  });

  test(
    'SPEC-0001 CA-07: started then vmServiceAvailable emit events',
    () async {
      final c = await connect();
      expect(c.requests('ide.listSessions'), hasLength(1));
      expect((c.sent.first['result']! as Map)['flaskVersion'], '0.1.0');
      expect(service.current.connected, isTrue);
      c.receive(started('s1', 'my app'));
      c.receive({
        'jsonrpc': '2.0',
        'method': 'session.vmServiceAvailable',
        'params': {'sessionId': 's1', 'vmServiceUri': 'ws://127.0.0.1:1/ws'},
      });
      await pump();
      final st = events.whereType<IdeSessionStarted>().single;
      expect(st.sessionId, const SessionId('s1'));
      expect(st.name, 'my app');
      final uri = events.whereType<VmServiceUriReceived>().single;
      expect(uri.sessionId, const SessionId('s1'));
      expect(uri.uri, 'ws://127.0.0.1:1/ws');
      // second different URI is ignored, unknown session is ignored
      c.receive({
        'jsonrpc': '2.0',
        'method': 'session.vmServiceAvailable',
        'params': {'sessionId': 's1', 'vmServiceUri': 'ws://other'},
      });
      c.receive({
        'jsonrpc': '2.0',
        'method': 'session.vmServiceAvailable',
        'params': {'sessionId': 'nope', 'vmServiceUri': 'ws://x'},
      });
      await pump();
      expect(events.whereType<VmServiceUriReceived>(), hasLength(1));
    },
  );

  test('SPEC-0001 CA-07: session.ended emits IdeSessionEnded', () async {
    final c = await connect();
    c.receive(started('s1'));
    c.receive({
      'jsonrpc': '2.0',
      'method': 'session.ended',
      'params': {'sessionId': 's1'},
    });
    await pump();
    expect(events.whereType<IdeSessionEnded>(), hasLength(1));
  });

  test(
    'SPEC-0001 CA-08: channel drop emits IdeLinkLost and both session ends',
    () async {
      final c = await connect();
      c.receive(started('s1'));
      c.receive(started('s2'));
      await pump();
      await c.drop();
      await pump();
      expect(events.whereType<IdeLinkLost>(), hasLength(1));
      expect(
        events.whereType<IdeSessionEnded>().map((e) => e.sessionId!.value),
        unorderedEquals(['s1', 's2']),
      );
      expect(service.current.connected, isFalse);
    },
  );

  test(
    'SPEC-0001 CA-09: listSessions registers running sessions with URI',
    () async {
      await connect([
        {
          'sessionId': 's1',
          'name': 'app',
          'vmServiceUri': 'ws://127.0.0.1:2/ws',
        },
        {'sessionId': 's2', 'name': 'other'},
      ]);
      expect(events.whereType<IdeSessionStarted>(), hasLength(2));
      final uri = events.whereType<VmServiceUriReceived>().single;
      expect(uri.sessionId, const SessionId('s1'));
      expect(uri.uri, 'ws://127.0.0.1:2/ws');
    },
  );

  test('SPEC-0001 CA-10: openLocation goes only to the owning link', () async {
    final a = await connect();
    final b = await connect();
    a.receive(started('sa'));
    b.receive(started('sb'));
    await pump();
    bus.publish(
      SourceLocationRequested(
        occurredAt: DateTime(2026),
        sessionId: const SessionId('sb'),
        location: const SourceLocation(
          uri: 'file:///x.dart',
          line: 3,
          column: 4,
        ),
      ),
    );
    expect(a.requests('ide.openLocation'), isEmpty);
    final req = b.requests('ide.openLocation').single;
    expect(req['params'], {'uri': 'file:///x.dart', 'line': 3, 'column': 4});
    // unknown session: ignored
    bus.publish(
      SourceLocationRequested(
        occurredAt: DateTime(2026),
        sessionId: const SessionId('zz'),
        location: const SourceLocation(uri: 'file:///x.dart', line: 1),
      ),
    );
    expect(b.requests('ide.openLocation'), hasLength(1));
  });

  test(
    'SPEC-0001 CA-10: session id owned by another link is not stolen',
    () async {
      final a = await connect();
      final b = await connect();
      a.receive(started('dup'));
      b.receive(started('dup'));
      await pump();
      expect(events.whereType<IdeSessionStarted>(), hasLength(1));
      bus.publish(
        SourceLocationRequested(
          occurredAt: DateTime(2026),
          sessionId: const SessionId('dup'),
          location: const SourceLocation(uri: 'file:///x.dart', line: 1),
        ),
      );
      expect(a.requests('ide.openLocation'), hasLength(1));
      expect(b.requests('ide.openLocation'), isEmpty);
    },
  );

  test('SPEC-0001 CA-08: stop emits link lost and session ended', () async {
    final c = await connect();
    c.receive(started('s1'));
    await pump();
    await service.stop();
    expect(events.whereType<IdeLinkLost>(), hasLength(1));
    expect(events.whereType<IdeSessionEnded>(), hasLength(1));
    expect(c.closed, isTrue);
  });
}
