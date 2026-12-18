import '../../../../shared_kernel/domain/session_id.dart';
import '../../domain/model/log_entry.dart';

sealed class EvaluationOutcome {
  const EvaluationOutcome();
}

final class EvaluationSucceeded extends EvaluationOutcome {
  const EvaluationSucceeded(this.text);
  final String text;
}

final class EvaluationFailed extends EvaluationOutcome {
  const EvaluationFailed(this.text);
  final String text;
}

/// Anticorruption port over the VM Service (SPEC-0003 section 7).
abstract interface class ConsoleGateway {
  /// Starts collecting the app output of [id] and emits one record per
  /// entry. Ends when the session's connection ends.
  /// [mainIsolateName] labels records whose event names no isolate.
  Stream<LogRecord> collect(
    SessionId id, {
    required String Function() mainIsolateName,
  });

  /// Evaluates [expression] in the root library of [isolateId].
  /// Never throws: every failure is an [EvaluationFailed].
  Future<EvaluationOutcome> evaluate(
    SessionId id,
    String isolateId,
    String expression,
  );
}
