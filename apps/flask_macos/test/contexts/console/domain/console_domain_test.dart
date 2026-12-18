import 'package:flask_macos/src/contexts/console/domain/model/console_log.dart';
import 'package:flask_macos/src/contexts/console/domain/model/evaluation.dart';
import 'package:flask_macos/src/contexts/console/domain/model/log_entry.dart';
import 'package:flask_macos/src/contexts/console/domain/model/log_level.dart';
import 'package:flask_macos/src/contexts/console/domain/model/log_source.dart';
import 'package:flask_macos/src/contexts/console/domain/services/stack_trace_parser.dart';
import 'package:flask_macos/src/shared_kernel/domain/session_id.dart';
import 'package:flask_macos/src/shared_kernel/domain/source_location.dart';
import 'package:flask_macos/src/shared_kernel/domain/result.dart';
import 'package:flutter_test/flutter_test.dart' hide Evaluation;

LogRecord rec(String m) => LogRecord(
  timestamp: DateTime(2026),
  isolate: 'main',
  source: LogSource.stdout,
  level: LogLevel.info,
  message: m,
);

void main() {
  final at = DateTime(2026);

  test('SPEC-0003 CA-04: level 850 rounds down to info', () {
    expect(LogLevel.fromValue(850), LogLevel.info);
    expect(LogLevel.fromValue(1000), LogLevel.severe);
    expect(LogLevel.fromValue(1), LogLevel.finest);
    expect(LogLevel.fromValue(5000), LogLevel.shout);
  });

  test('SPEC-0003 CA-07: 20 001 entries keep 20 000 and drop the oldest', () {
    final log = ConsoleLog(const SessionId('s'));
    for (var i = 0; i <= consoleBufferCapacity; i++) {
      log.append(rec('m$i'), at);
    }
    expect(log.length, consoleBufferCapacity);
    expect(log.entries.first.message, 'm1');
    expect(log.droppedCount, 1);
    final seqs = log.entries.map((e) => e.sequence).toList();
    expect(seqs, orderedEquals([...seqs]..sort()));
  });

  test('SPEC-0003 CA-12: clear empties the buffer, sequence keeps going', () {
    final log = ConsoleLog(const SessionId('s'))
      ..append(rec('a'), at)
      ..append(rec('b'), at);
    log.clear(at);
    expect(log.length, 0);
    log.append(rec('c'), at);
    expect(log.entries.single.sequence, 2);
  });

  test('SPEC-0003 CA-11: blank expression is rejected', () {
    expect(Evaluation.start('   '), isA<Err<Evaluation, String>>());
    expect(Evaluation.start(''), isA<Err<Evaluation, String>>());
    final ok = Evaluation.start(' 1 + 1 ') as Ok<Evaluation, String>;
    expect(ok.value.expression, '1 + 1');
    expect(ok.value.state, EvaluationState.running);
  });

  test('SPEC-0003 CA-06: frame with package location is parsed', () {
    final frames = StackTraceParser.parse(
      '#0      main (package:sample_app/main.dart:42:7)\n'
      '#1      _run (file:///Users/a/lib/x.dart:10:3)\n'
      '#2      dart:core-patch (dart:core/object.dart:1:1)\n'
      '<asynchronous suspension>\n'
      'noise',
    );
    expect(frames, hasLength(4));
    expect(
      frames[0].location,
      const SourceLocation(
        uri: 'package:sample_app/main.dart',
        line: 42,
        column: 7,
      ),
    );
    expect(frames[1].location?.uri, 'file:///Users/a/lib/x.dart');
    expect(frames[2].location, isNull);
    expect(frames[3].text, '<asynchronous suspension>');
  });
}
