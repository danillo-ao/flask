@Tags(['integration'])
library;

// Runs fixtures/sample_app for real, so it needs a macOS display and Xcode.
// Run with: flutter test --tags integration
import 'dart:async';

import 'package:flask_macos/src/bootstrap/vm_channel_adapter.dart';
import 'package:flask_macos/src/contexts/console/application/ports/console_gateway.dart';
import 'package:flask_macos/src/contexts/console/domain/model/log_entry.dart';
import 'package:flask_macos/src/contexts/console/domain/model/log_level.dart';
import 'package:flask_macos/src/contexts/console/domain/model/log_source.dart';
import 'package:flask_macos/src/contexts/console/infrastructure/vm_console_gateway.dart';
import 'package:flask_macos/src/contexts/session/application/ports/vm_service_gateway.dart';
import 'package:flask_macos/src/contexts/session/public.dart';
import 'package:flask_macos/src/contexts/session/infrastructure/vm_service_gateway_impl.dart';
import 'package:flask_macos/src/shared_kernel/domain/session_id.dart';
import 'package:flutter_test/flutter_test.dart';

import '../../../support/running_app.dart';

const _id = SessionId('it');

class _Channels implements VmChannels {
  _Channels(this.channel);
  final VmChannel channel;
  @override
  VmChannel? channelOf(SessionId id) => channel;
}

Future<void> _until(bool Function() cond) async {
  for (var i = 0; i < 40 && !cond(); i++) {
    await Future<void>.delayed(const Duration(milliseconds: 100));
  }
}

void main() {
  RunningApp? app;
  late VmConsoleGateway gateway;
  late VmServiceConnection conn;
  late String isolateId;
  final got = <LogRecord>[];

  setUp(() async {
    got.clear();
    app = await RunningApp.start('debug');
    final (c, hs) = await const VmServiceGatewayImpl().connect(app!.wsUri);
    conn = c;
    isolateId = hs.isolates.firstWhere((i) => i.name == 'main').id;
    gateway = VmConsoleGateway((id) => rawChannelOf(_Channels(conn), id));
    gateway.collect(_id, mainIsolateName: () => 'main').listen(got.add);
    await Future<void>.delayed(const Duration(milliseconds: 500));
  });

  tearDown(() async {
    await conn.close();
    final running = app;
    app = null;
    try {
      await running?.stop();
    } on Object {
      running?.kill();
    }
  });

  Future<EvaluationOutcome> eval(String e) =>
      gateway.evaluate(_id, isolateId, e);

  test('SPEC-0003 CA-01: print appears as stdout info', () async {
    await eval("flaskPrint('olá')");
    await _until(() => got.any((r) => r.message == 'olá'));
    final r = got.firstWhere((r) => r.message == 'olá');
    expect(r.source, LogSource.stdout);
    expect(r.level, LogLevel.info);
  });

  test('SPEC-0003 CA-03/04: developer.log keeps logger and level', () async {
    await eval("flaskLog('x', 'auth', 1000)");
    await eval("flaskLog('y', 'auth', 850)");
    await _until(
      () => got.where((r) => r.source == LogSource.logging).length >= 2,
    );
    final logs = got.where((r) => r.source == LogSource.logging).toList();
    expect(logs[0].loggerName, 'auth');
    expect(logs[0].level, LogLevel.severe);
    expect(logs[1].level, LogLevel.info);
  });

  test('SPEC-0003 CA-05: Flutter error becomes a severe entry', () async {
    await eval('flaskLayoutError()');
    await _until(() => got.any((r) => r.source == LogSource.flutterError));
    final r = got.firstWhere((r) => r.source == LogSource.flutterError);
    expect(r.level, LogLevel.severe);
    expect('${r.message}${r.error}', contains('RenderFlex overflowed'));
  });

  test(
    'SPEC-0003 CA-09/10: evaluates 1 + 1 and reports compile errors',
    () async {
      final ok = await eval('1 + 1');
      expect((ok as EvaluationSucceeded).text, '2');
      final bad = await eval('naoExiste');
      expect(bad, isA<EvaluationFailed>());
      expect((bad as EvaluationFailed).text, contains('naoExiste'));
    },
  );
}
