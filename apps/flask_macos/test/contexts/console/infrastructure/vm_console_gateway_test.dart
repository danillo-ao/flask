import 'dart:async';
import 'dart:convert';

import 'package:flask_macos/src/contexts/console/application/ports/console_gateway.dart';
import 'package:flask_macos/src/contexts/console/domain/model/log_entry.dart';
import 'package:flask_macos/src/contexts/console/domain/model/log_level.dart';
import 'package:flask_macos/src/contexts/console/domain/model/log_source.dart';
import 'package:flask_macos/src/contexts/console/infrastructure/raw_vm_channel.dart';
import 'package:flask_macos/src/contexts/console/infrastructure/vm_console_gateway.dart';
import 'package:flask_macos/src/shared_kernel/domain/session_id.dart';
import 'package:flutter_test/flutter_test.dart';

class _Channel implements RawVmChannel {
  final streams = <String, StreamController<Map<String, Object?>>>{};
  final listened = <String>[];
  final calls = <String>[];
  Map<String, Map<String, Object?>> answers = {};
  Object? error;

  StreamController<Map<String, Object?>> _c(String s) =>
      streams.putIfAbsent(s, StreamController<Map<String, Object?>>.broadcast);

  @override
  Future<void> listenStream(String stream) async => listened.add(stream);
  @override
  Stream<Map<String, Object?>> streamEvents(String stream) => _c(stream).stream;
  @override
  Future<Map<String, Object?>> call(
    String method, [
    Map<String, Object?> params = const {},
  ]) async {
    calls.add(method);
    final e = error;
    if (e != null && method == 'evaluate') throw e;
    return answers[method] ?? const {};
  }
}

String b64(String s) => base64Encode(utf8.encode(s));

Future<void> flush() => Future<void>.delayed(Duration.zero);

void main() {
  const id = SessionId('s');
  late _Channel channel;
  late VmConsoleGateway gateway;
  late List<LogRecord> got;

  setUp(() async {
    channel = _Channel();
    gateway = VmConsoleGateway((_) => channel);
    got = [];
    gateway.collect(id, mainIsolateName: () => 'main').listen(got.add);
    await flush();
  });

  test('listens to the four streams', () {
    expect(
      channel.listened,
      unorderedEquals(['Stdout', 'Stderr', 'Logging', 'Extension']),
    );
  });

  test(
    'SPEC-0003 CA-01/02: WriteEvent lines become stdout info entries',
    () async {
      channel.streams['Stdout']!.add({
        'kind': 'WriteEvent',
        'timestamp': 1000,
        'bytes': b64('a\nb\n'),
      });
      await flush();
      expect(got.map((r) => r.message), ['a', 'b']);
      expect(got.first.source, LogSource.stdout);
      expect(got.first.level, LogLevel.info);
      expect(got.first.isolate, 'main');
    },
  );

  test(
    'SPEC-0003 CA-01: Apple print prefix is stripped, newline may come later',
    () async {
      channel.streams['Stdout']!.add({
        'timestamp': 1,
        'bytes': b64('flutter: olá'),
      });
      await flush();
      expect(got, isEmpty);
      channel.streams['Stdout']!.add({'timestamp': 2, 'bytes': b64('\n')});
      await flush();
      expect(got.single.message, 'olá');
      expect(got.single.level, LogLevel.info);
    },
  );

  test('an unfinished line is flushed after a short wait', () async {
    channel.streams['Stdout']!.add({'bytes': b64('no newline')});
    await Future<void>.delayed(const Duration(milliseconds: 300));
    expect(got.single.message, 'no newline');
  });

  test('stderr maps to severe and UTF-8 is decoded', () async {
    channel.streams['Stderr']!.add({'bytes': b64('olá\n')});
    await flush();
    expect(got.single.message, 'olá');
    expect(got.single.level, LogLevel.severe);
    expect(got.single.source, LogSource.stderr);
  });

  test(
    'SPEC-0003 CA-03: dart:developer log keeps logger and severity',
    () async {
      channel.streams['Logging']!.add({
        'isolate': {'id': 'i1', 'name': 'main'},
        'logRecord': {
          'level': 1000,
          'time': 5,
          'message': {'kind': 'String', 'valueAsString': 'x'},
          'loggerName': {'kind': 'String', 'valueAsString': 'auth'},
          'error': {'kind': 'Null', 'valueAsString': 'null'},
        },
      });
      await flush();
      final r = got.single;
      expect(r.source, LogSource.logging);
      expect(r.loggerName, 'auth');
      expect(r.level, LogLevel.severe);
      expect(r.message, 'x');
      expect(r.error, isNull);
    },
  );

  test('SPEC-0003 CA-04: level 850 is info', () async {
    channel.streams['Logging']!.add({
      'logRecord': {
        'level': 850,
        'message': {'kind': 'String', 'valueAsString': 'x'},
      },
    });
    await flush();
    expect(got.single.level, LogLevel.info);
  });

  test('truncated strings are completed with getObject', () async {
    channel.answers['getObject'] = {'valueAsString': 'the full text'};
    channel.streams['Logging']!.add({
      'isolate': {'id': 'i1', 'name': 'main'},
      'logRecord': {
        'level': 800,
        'message': {
          'id': 'o1',
          'kind': 'String',
          'valueAsString': 'the f',
          'valueAsStringIsTruncated': true,
        },
      },
    });
    await flush();
    expect(got.single.message, 'the full text');
    expect(channel.calls, contains('getObject'));
  });

  test(
    'SPEC-0003 CA-05: Flutter.Error becomes a severe flutterError entry',
    () async {
      channel.streams['Extension']!.add({
        'extensionKind': 'Flutter.Error',
        'extensionData': {
          'description': 'A RenderFlex overflowed by 10 pixels',
          'renderedErrorText':
              '══ Exception caught ══\nA RenderFlex overflowed.\n'
              '#0 main (package:sample_app/main.dart:42:7)',
        },
      });
      channel.streams['Extension']!.add({'extensionKind': 'Other'});
      await flush();
      final r = got.single;
      expect(r.source, LogSource.flutterError);
      expect(r.level, LogLevel.severe);
      expect(r.message, contains('RenderFlex'));
      expect(r.error, contains('Exception caught'));
      expect(r.stackTrace.single.location?.line, 42);
    },
  );

  test(
    'SPEC-0003 CA-09: evaluates in the root library with breakpoints off',
    () async {
      channel.answers['getIsolate'] = {
        'rootLib': {'id': 'lib1'},
      };
      channel.answers['evaluate'] = {'type': '@Instance', 'valueAsString': '2'};
      final o = await gateway.evaluate(id, 'i1', '1 + 1');
      expect((o as EvaluationSucceeded).text, '2');
      expect(channel.calls, ['getIsolate', 'evaluate']);
    },
  );

  test('instance without valueAsString shows class and id', () async {
    channel.answers['getIsolate'] = {
      'rootLib': {'id': 'lib1'},
    };
    channel.answers['evaluate'] = {
      'type': '@Instance',
      'class': {'name': 'Foo'},
      'id': 'objects/1',
    };
    final o = await gateway.evaluate(id, 'i1', 'Foo()');
    expect((o as EvaluationSucceeded).text, 'Foo (objects/1)');
  });

  test('SPEC-0003 CA-10: RPC error becomes a failed evaluation', () async {
    channel.answers['getIsolate'] = {
      'rootLib': {'id': 'lib1'},
    };
    channel.error = const RawVmCallException(
      'Expression compilation error',
      details: "Undefined name 'naoExiste'.",
    );
    final o = await gateway.evaluate(id, 'i1', 'naoExiste');
    expect((o as EvaluationFailed).text, contains('naoExiste'));
  });

  test('@Error result is a failed evaluation', () async {
    channel.answers['getIsolate'] = {
      'rootLib': {'id': 'lib1'},
    };
    channel.answers['evaluate'] = {'type': '@Error', 'message': 'boom'};
    final o = await gateway.evaluate(id, 'i1', 'x');
    expect((o as EvaluationFailed).text, 'boom');
  });

  test('a disconnected session fails the evaluation', () async {
    final g = VmConsoleGateway((_) => null);
    expect(await g.evaluate(id, 'i1', '1'), isA<EvaluationFailed>());
    expect(await g.collect(id, mainIsolateName: () => 'main').isEmpty, isTrue);
  });
}
