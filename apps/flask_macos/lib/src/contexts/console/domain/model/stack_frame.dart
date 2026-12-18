import '../../../../shared_kernel/domain/source_location.dart';

/// One line of a stack trace; [location] is set when it names a `file:` or
/// `package:` source with a line.
final class StackFrame {
  const StackFrame(this.text, [this.location]);
  final String text;
  final SourceLocation? location;

  @override
  bool operator ==(Object other) =>
      other is StackFrame && other.text == text && other.location == location;
  @override
  int get hashCode => Object.hash(text, location);
}
