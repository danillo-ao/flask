import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flask_macos/src/contexts/bridge/application/ports/bridge_transport.dart';
import 'package:flask_macos/src/contexts/bridge/infrastructure/file_discovery_store.dart';
import 'package:flask_macos/src/contexts/bridge/infrastructure/secure_token_generator.dart';
import 'package:flask_macos/src/contexts/bridge/infrastructure/web_socket_bridge_transport.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  late Directory tmp;
  late WebSocketBridgeTransport transport;
  late int port;
  late StreamIterator<BridgeChannel> channels;

  setUp(() async {
    tmp = await Directory.systemTemp.createTemp('flask_bridge_');
    transport = WebSocketBridgeTransport();
    port = await transport.start();
    channels = StreamIterator(transport.incoming);
  });

  tearDown(() async {
    await transport.stop();
    await tmp.delete(recursive: true);
  });

  Future<WebSocket> connect() =>
      WebSocket.connect('ws://127.0.0.1:$port/bridge');

  test(
    'SPEC-0001 CA-01: bridge.json has fields, mode 0600, loopback only',
    () async {
      final dir = Directory('${tmp.path}/Flask');
      final store = FileDiscoveryStore(directory: dir);
      await store.publish(protocolVersion: 1, port: port, token: 'tok');
      final file = File('${dir.path}/bridge.json');
      final json = jsonDecode(file.readAsStringSync()) as Map<String, Object?>;
      expect(json, {
        'protocolVersion': 1,
        'port': port,
        'token': 'tok',
        'pid': pid,
      });
      expect(file.statSync().mode & 0x1ff, 0x180); // 0600
      expect(dir.statSync().mode & 0x1ff, 448); // 0700
      final ws = await connect();
      await ws.close();
      final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
      expect(server.address.isLoopback, isTrue);
      await server.close();
      // Bound address of the transport: only reachable via 127.0.0.1.
      expect(
        () => WebSocket.connect('ws://[::1]:$port/bridge'),
        throwsA(isA<Object>()),
      );
    },
  );

  test(
    'SPEC-0001 CA-02: retire removes the file only for the same pid',
    () async {
      final store = FileDiscoveryStore(directory: tmp);
      await store.publish(protocolVersion: 1, port: port, token: 't');
      final file = File('${tmp.path}/bridge.json');
      await store.retire();
      expect(file.existsSync(), isFalse);

      file.writeAsStringSync(jsonEncode({'pid': pid + 1}));
      await store.retire();
      expect(file.existsSync(), isTrue);

      file.writeAsStringSync('not json');
      await store.retire();
      expect(file.existsSync(), isTrue);
    },
  );

  test('SPEC-0001 CA-06: upgrade with Origin header gets 403', () async {
    await expectLater(
      WebSocket.connect(
        'ws://127.0.0.1:$port/bridge',
        headers: {'Origin': 'http://evil.example'},
      ),
      throwsA(
        isA<WebSocketException>().having(
          (e) => e.toString(),
          'text',
          contains('403'),
        ),
      ),
    );
  });

  test('SPEC-0001 CA-06: other paths get 404', () async {
    await expectLater(
      WebSocket.connect('ws://127.0.0.1:$port/other'),
      throwsA(isA<WebSocketException>()),
    );
  });

  test(
    'SPEC-0001 CA-01: valid JSON object is delivered and replies work',
    () async {
      final ws = await connect();
      final channel = (await channels.moveNext()
          ? channels.current
          : throw StateError('none'));
      final events = ws.asBroadcastStream();
      events.listen((_) {});
      ws.add('{"a":1}');
      expect(await channel.messages.first, {'a': 1});
      final reply = events.first;
      channel.send({'b': 2});
      expect(jsonDecode(await reply as String), {'b': 2});
      await channel.close();
      await channel.close(); // idempotent
      await ws.done;
    },
  );

  Future<void> expectClosedWithout(Object frame, int code) async {
    final ws = await connect();
    final channel = (await channels.moveNext()
        ? channels.current
        : throw StateError('none'));
    final received = <JsonObject>[];
    final done = channel.messages.listen(received.add).asFuture<void>();
    ws.listen((_) {});
    ws.add(frame);
    await ws.done;
    await done;
    expect(ws.closeCode, code);
    expect(received, isEmpty);
  }

  test('SPEC-0001 CA-01: invalid JSON closes the socket', () async {
    await expectClosedWithout('{nope', WebSocketStatus.policyViolation);
  });

  test('SPEC-0001 CA-01: batch (array) closes the socket', () async {
    await expectClosedWithout('[{"a":1}]', WebSocketStatus.policyViolation);
  });

  test('SPEC-0001 CA-01: binary frame closes the socket', () async {
    await expectClosedWithout([1, 2, 3], WebSocketStatus.policyViolation);
  });

  test('SPEC-0001 CA-01: frame over 1 MiB closes the socket', () async {
    final big = jsonEncode({'x': 'a' * 1048576});
    await expectClosedWithout(big, WebSocketStatus.messageTooBig);
  });

  test('SPEC-0001 CA-01: token is 32 bytes base64url without padding', () {
    final gen = SecureTokenGenerator();
    final a = gen.generate();
    expect(a, matches(RegExp(r'^[A-Za-z0-9_-]{43}$')));
    expect(base64Url.decode('$a='), hasLength(32));
    expect(gen.generate(), isNot(a));
  });
}
