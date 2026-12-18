import 'package:flask_macos/src/contexts/session/domain/events/session_events.dart';
import 'package:flask_macos/src/contexts/session/domain/model/build_mode.dart';
import 'package:flask_macos/src/contexts/session/domain/model/debug_session.dart';
import 'package:flask_macos/src/contexts/session/domain/model/vm_service_uri.dart';
import 'package:flask_macos/src/shared_kernel/domain/isolate_ref.dart';
import 'package:flask_macos/src/shared_kernel/domain/result.dart';
import 'package:flask_macos/src/shared_kernel/domain/session_id.dart';
import 'package:flutter_test/flutter_test.dart';

final _t = DateTime(2026);
const _main1 = IsolateRef(id: 'i1', name: 'main');
const _main2 = IsolateRef(id: 'i2', name: 'main');
const _worker = IsolateRef(id: 'w1', name: 'worker');

DebugSession _connected(List<IsolateRef> isolates) {
  final s = DebugSession(sessionId: const SessionId('s'), name: 'app');
  s.startConnecting(_uri('ws://127.0.0.1:1/a/ws'));
  s.connect(
    protocolVersion: '4.0',
    isolates: isolates,
    buildMode: BuildMode.debug,
    at: _t,
  );
  return s;
}

VmServiceUri _uri(String raw) =>
    (VmServiceUri.parse(raw) as Ok<VmServiceUri, String>).value;

void main() {
  test('SPEC-0002 CA-01: host nao local e rejeitado', () {
    final r = VmServiceUri.parse('http://192.168.0.10:5000/abc=/');
    expect((r as Err).error, 'host não local');
  });

  test('SPEC-0002 CA-02: http e ws normalizam para a mesma URI', () {
    for (final raw in [
      'http://127.0.0.1:5000/abc=/',
      'ws://127.0.0.1:5000/abc=/ws',
    ]) {
      expect(
        ((VmServiceUri.parse(raw) as Ok).value as VmServiceUri).value,
        'ws://127.0.0.1:5000/abc=/ws',
      );
    }
  });

  test('SPEC-0002 CA-02: https vira wss e ::1 e localhost sao aceitos', () {
    expect(
      ((VmServiceUri.parse('https://localhost:1/x/') as Ok).value
              as VmServiceUri)
          .value,
      'wss://localhost:1/x/ws',
    );
    expect(
      ((VmServiceUri.parse('http://[::1]:1/x/') as Ok).value as VmServiceUri)
          .value,
      'ws://[::1]:1/x/ws',
    );
  });

  test('SPEC-0002 CA-01: esquema desconhecido e rejeitado', () {
    expect(
      VmServiceUri.parse('ftp://127.0.0.1:1/'),
      isA<Err<VmServiceUri, String>>(),
    );
  });

  test('SPEC-0002 CA-06: isolate principal prefere o chamado main', () {
    final s = _connected([_worker, _main1]);
    expect(s.mainIsolate, _main1);
    expect(_connected([_worker]).mainIsolate, _worker);
  });

  test('SPEC-0002 CA-06: hot restart troca o principal sem desconectar', () {
    final s = _connected([_main1]);
    final events = [
      ...s.isolateExited('i1', _t),
      ...s.isolateStarted(_main2, _t),
    ];
    expect(events.map((e) => e.runtimeType), [
      IsolateExited,
      IsolateStarted,
      MainIsolateChanged,
    ]);
    expect(s.state, DebugSessionState.connected);
    expect(s.mainIsolate, _main2);
    expect(s.isolates.containsKey('i2'), isTrue);
  });

  test('SPEC-0002 CA-07: reload emite IsolateReloaded', () {
    final s = _connected([_main1]);
    expect(s.isolateReloaded('i1', _t).single, isA<IsolateReloaded>());
    expect(s.isolateReloaded('nope', _t), isEmpty);
  });

  test('SPEC-0002 CA-08: desconectada e terminal', () {
    final s = _connected([_main1]);
    expect(s.disconnect(_t).single, isA<SessionDisconnected>());
    expect(s.disconnect(_t), isEmpty);
    expect(s.isolateStarted(_worker, _t), isEmpty);
    expect(s.isolateExited('i1', _t), isEmpty);
    expect(s.fail('x', _t), isEmpty);
    expect(s.startConnecting(_uri('ws://localhost:1/a/')), isEmpty);
    expect(s.state, DebugSessionState.disconnected);
  });

  test('SPEC-0002 CA-08: mainIsolate sempre esta em isolates', () {
    final s = _connected([_main1, _worker]);
    s.isolateExited('i1', _t);
    expect(s.mainIsolate, _worker);
    expect(s.isolates.values, contains(s.mainIsolate));
  });
}
