import 'dart:async';
import 'dart:convert';
import 'dart:io';

/// A running `flutter run --machine` of the fixture.
class RunningApp {
  RunningApp(this._process, this.appId, this.wsUri);
  final Process _process;
  final String appId;
  final String wsUri;
  int _id = 0;

  static Future<RunningApp> start(String mode) async {
    final process = await Process.start('flutter', [
      'run',
      '-d',
      'macos',
      '--$mode',
      '--machine',
    ], workingDirectory: '../../fixtures/sample_app');
    final ws = Completer<(String, String)>();
    String? appId;
    process.stdout
        .transform(utf8.decoder)
        .transform(const LineSplitter())
        .listen((line) {
          if (!line.startsWith('[')) return;
          final Object? decoded;
          try {
            decoded = jsonDecode(line);
          } on FormatException {
            return; // engine log line that merely starts with '['
          }
          for (final e in decoded as List<dynamic>) {
            final event = e as Map<String, dynamic>;
            final params = event['params'] as Map<String, dynamic>? ?? {};
            if (event['event'] == 'app.start') {
              appId = params['appId'] as String?;
            }
            if (event['event'] == 'app.debugPort' && !ws.isCompleted) {
              ws.complete((
                params['wsUri'] as String,
                params['appId'] as String,
              ));
            }
          }
        });
    process.stderr.drain<void>();
    final (uri, id) = await ws.future.timeout(const Duration(minutes: 4));
    return RunningApp(process, appId ?? id, uri);
  }

  Future<void> _send(String method, Map<String, Object?> params) async {
    _process.stdin.writeln(
      jsonEncode([
        {
          'id': ++_id,
          'method': method,
          'params': {'appId': appId, ...params},
        },
      ]),
    );
    await _process.stdin.flush();
  }

  Future<void> restart({required bool full}) =>
      _send('app.restart', {'fullRestart': full, 'pause': false});

  Future<void> stop() async {
    await _send('app.stop', {});
    await _process.exitCode.timeout(const Duration(seconds: 30));
  }

  void kill() => _process.kill();
}
