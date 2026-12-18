import '../../../../shared_kernel/domain/result.dart';

enum EvaluationState { running, succeeded, failed }

/// Glossary: Avaliação.
final class Evaluation {
  Evaluation._(this.expression);

  /// Blank expressions are rejected (the error is the user-facing reason).
  static Result<Evaluation, String> start(String expression) {
    final trimmed = expression.trim();
    if (trimmed.isEmpty) return const Err('Expressão vazia.');
    return Ok(Evaluation._(trimmed));
  }

  final String expression;
  EvaluationState _state = EvaluationState.running;
  String? _resultText;
  String? _errorText;

  EvaluationState get state => _state;
  String? get resultText => _resultText;
  String? get errorText => _errorText;

  void succeed(String text) {
    if (_state != EvaluationState.running) return;
    _state = EvaluationState.succeeded;
    _resultText = text;
  }

  void fail(String text) {
    if (_state != EvaluationState.running) return;
    _state = EvaluationState.failed;
    _errorText = text;
  }
}
