@Tags(['integration'])
library;

// Runs fixtures/sample_app for real (`flutter run -d macos --machine`), so it
// needs a macOS display and Xcode. Run with: flutter test --tags integration
import 'dart:async';
import 'dart:io';

import 'package:flask_macos/src/contexts/session/application/ports/vm_service_gateway.dart';
import 'package:flask_macos/src/contexts/session/infrastructure/forbidden_methods_guard.dart';
import 'package:flask_macos/src/contexts/session/infrastructure/vm_service_gateway_impl.dart';
import 'package:flutter_test/flutter_test.dart';

import '../../../support/running_app.dart';

Future<void> _until(bool Function() cond) async {
  for (var i = 0; i < 60 && !cond(); i++) {
    await Future<void>.delayed(const Duration(milliseconds: 500));
  }
}

void main() {
  final methods = <String>[];
  late VmServiceGatewayImpl gateway;
  RunningApp? app;

  setUp(() {
    methods.clear();
    gateway = VmServiceGatewayImpl(onMethod: methods.add);
  });
  // kill() alone leaves the macOS app and its DDS orphaned (one window per
  // test); app.stop makes `flutter run` terminate the app first.
  tearDown(() async {
    final running = app;
    app = null;
    if (running == null) return;
    try {
      await running.stop();
    } on Object {
      running.kill();
    }
  });

  void expectNoForbidden() => expect(
    methods.where(forbiddenVmServiceMethods.contains),
    isEmpty,
    reason: 'sent: $methods',
  );

  Future<(VmServiceConnection, VmHandshake, VmIsolateProbe)> attach() async {
    final (conn, hs) = await gateway.connect(app!.wsUri);
    final main = hs.isolates.firstWhere((i) => i.name == 'main');
    return (conn, hs, await conn.probeIsolate(main.id));
  }

  test(
    'SPEC-0002 CA-03: debug app yields debug mode and isolate main',
    () async {
      app = await RunningApp.start('debug');
      final (conn, hs, probe) = await attach();
      expect(probe.runnable, isTrue);
      expect(probe.debugServiceExtensions, isTrue);
      expect(hs.isolates.map((i) => i.name), contains('main'));
      await conn.close();
      expectNoForbidden();
    },
  );

  test('SPEC-0002 CA-04: profile app yields profile mode', () async {
    app = await RunningApp.start('profile');
    final (conn, _, probe) = await attach();
    expect(probe.debugServiceExtensions, isFalse);
    await conn.close();
  });

  test(
    'SPEC-0002 CA-06/07/08/10: reload, restart, stop; no control calls',
    () async {
      app = await RunningApp.start('debug');
      final (conn, hs, _) = await attach();
      DateTime? closedAt;
      unawaited(conn.closed.then((_) => closedAt = DateTime.now()));
      final events = <VmIsolateEvent>[];
      conn.isolateEvents.listen(events.add);

      // CA-07: the tool skips the reload when no source changed.
      final main = File('../../fixtures/sample_app/lib/main.dart');
      final original = main.readAsStringSync();
      addTearDown(() => main.writeAsStringSync(original));
      await Future<void>.delayed(const Duration(seconds: 2)); // mtime gap
      main.writeAsStringSync('$original\n// touched by test\n');
      await app!.restart(full: false);
      await _until(() => events.whereType<VmIsolateReloaded>().isNotEmpty);
      expect(events.whereType<VmIsolateReloaded>(), isNotEmpty);

      // CA-06
      events.clear();
      await app!.restart(full: true);
      await _until(() => events.whereType<VmIsolateStarted>().isNotEmpty);
      final exited = events.whereType<VmIsolateExited>().map(
        (e) => e.isolateId,
      );
      final started = events.whereType<VmIsolateStarted>().map(
        (e) => e.isolate,
      );
      expect(exited, contains(hs.isolates.first.id));
      expect(started.map((i) => i.name), contains('main'));
      expect(closedAt, isNull, reason: 'hot restart must not close the socket');

      // CA-08
      await app!.stop();
      await conn.closed.timeout(const Duration(seconds: 15));

      // CA-10
      expectNoForbidden();
    },
  );

  // CA-11 needs a breakpoint hit in VS Code, which cannot be automated here.
  // This only proves the Flask side: connecting never sends control calls,
  // so it cannot resume a paused app. The pause itself stays manual.
  test('SPEC-0002 CA-11: attaching sends no execution-control call', () async {
    app = await RunningApp.start('debug');
    final (conn, _, _) = await attach();
    await Future<void>.delayed(const Duration(seconds: 2));
    expectNoForbidden();
    expect(methods, containsAll(['getVersion', 'getVM', 'streamListen']));
    await conn.close();
  });
}
