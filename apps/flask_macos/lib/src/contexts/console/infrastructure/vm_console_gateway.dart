import 'dart:async';

import '../../../shared_kernel/domain/session_id.dart';
import '../application/ports/console_gateway.dart';
import '../domain/model/log_entry.dart';
import '../domain/model/log_source.dart';
import 'raw_vm_channel.dart';
import 'vm_event_parser.dart';

const _maxStringLength = 64 * 1024;
const _tailFlushDelay = Duration(milliseconds: 200);
const evaluationTimeout = Duration(seconds: 5);

final class VmConsoleGateway implements ConsoleGateway {
  const VmConsoleGateway(this._channelOf);
  final RawVmChannelLookup _channelOf;

  @override
  Stream<LogRecord> collect(
    SessionId id, {
    required String Function() mainIsolateName,
  }) {
    final channel = _channelOf(id);
    if (channel == null) return const Stream.empty();
    final out = StreamController<LogRecord>();
    final subs = <StreamSubscription<void>>[];
    var open = 4;
    void done() {
      if (--open == 0) unawaited(out.close());
    }

    StreamSubscription<void> listen(
      String stream,
      Future<Iterable<LogRecord>> Function(Map<String, Object?>) convert,
    ) => channel
        .streamEvents(stream)
        .asyncMap(convert) // keeps the VM order within one stream
        .listen(
          (records) => records.forEach(out.add),
          onError: (Object _) {},
          onDone: done,
        );

    // Waits for a newline; flushes a tail that stays unfinished.
    StreamSubscription<void> listenWrites(String stream, LogSource source) {
      final lines = WriteLineAssembler(source);
      Timer? flush;
      return channel
          .streamEvents(stream)
          .listen(
            (e) {
              flush?.cancel();
              lines.add(e, isolateName: mainIsolateName()).forEach(out.add);
              if (lines.hasTail) {
                flush = Timer(_tailFlushDelay, () {
                  final r = lines.flushTail();
                  if (r != null && !out.isClosed) out.add(r);
                });
              }
            },
            onError: (Object _) {},
            onDone: () {
              flush?.cancel();
              final r = lines.flushTail();
              if (r != null) out.add(r);
              done();
            },
          );
    }

    out.onListen = () {
      subs
        ..add(listenWrites('Stdout', LogSource.stdout))
        ..add(listenWrites('Stderr', LogSource.stderr))
        ..add(listen('Logging', (e) => _logging(channel, e, mainIsolateName())))
        ..add(
          listen('Extension', (e) async {
            final r = parseFlutterError(e, isolateName: mainIsolateName());
            return r == null ? const [] : [r];
          }),
        );
      for (final stream in const ['Stdout', 'Stderr', 'Logging', 'Extension']) {
        unawaited(channel.listenStream(stream).catchError((Object _) {}));
      }
    };
    out.onCancel = () async {
      for (final s in subs) {
        await s.cancel();
      }
    };
    return out.stream;
  }

  Future<List<LogRecord>> _logging(
    RawVmChannel channel,
    Map<String, Object?> event,
    String isolateName,
  ) async {
    final rec = event['logRecord'];
    if (rec is! Map) return const [];
    final isolateId = isolateIdOf(event);
    Future<String?> text(Object? ref) async {
      if (!isTruncatedString(ref) || isolateId == null) return stringOf(ref);
      try {
        final full = await channel.call('getObject', {
          'isolateId': isolateId,
          'objectId': (ref! as Map)['id'],
          'offset': 0,
          'count': _maxStringLength,
        });
        return stringOf(full) ?? stringOf(ref);
      } on RawVmCallException {
        return stringOf(ref); // the object was collected: keep the prefix
      }
    }

    return [
      logRecordOf(
        event,
        isolateName: isolateName,
        message: await text(rec['message']),
        loggerName: await text(rec['loggerName']),
        error: await text(rec['error']),
        stackTrace: await text(rec['stackTrace']),
      ),
    ];
  }

  @override
  Future<EvaluationOutcome> evaluate(
    SessionId id,
    String isolateId,
    String expression,
  ) async {
    final channel = _channelOf(id);
    if (channel == null) return const EvaluationFailed('Sessão desconectada.');
    try {
      final isolate = await channel.call('getIsolate', {
        'isolateId': isolateId,
      });
      final rootLib = (isolate['rootLib'] as Map?)?['id'];
      if (rootLib is! String) {
        return const EvaluationFailed('Biblioteca raiz não encontrada.');
      }
      final r = await channel
          .call('evaluate', {
            'isolateId': isolateId,
            'targetId': rootLib,
            'expression': expression,
            'disableBreakpoints': true,
          })
          .timeout(evaluationTimeout);
      return _outcome(r);
    } on TimeoutException {
      return EvaluationFailed(
        'Tempo esgotado (${evaluationTimeout.inSeconds} s).',
      );
    } on RawVmCallException catch (e) {
      return EvaluationFailed(e.details ?? e.message);
    } on Object catch (e) {
      return EvaluationFailed('$e');
    }
  }

  EvaluationOutcome _outcome(Map<String, Object?> r) {
    final type = '${r['type']}';
    if (type == '@Error' || type == 'Error') {
      return EvaluationFailed('${r['message'] ?? 'Erro de avaliação.'}');
    }
    final value = r['valueAsString'];
    if (value is String) return EvaluationSucceeded(value);
    final cls = (r['class'] as Map?)?['name'] ?? '?';
    return EvaluationSucceeded('$cls (${r['id']})');
  }
}
