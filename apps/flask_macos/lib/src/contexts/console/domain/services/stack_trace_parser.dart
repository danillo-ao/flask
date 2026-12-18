import '../../../../shared_kernel/domain/source_location.dart';
import '../model/stack_frame.dart';

/// Turns the text of a Dart stack trace into frames (SPEC-0003 section 5).
abstract final class StackTraceParser {
  static final _location = RegExp(
    r'((?:package:|file://)[^\s()]*?\.dart):(\d+)(?::(\d+))?',
  );
  static final _frameLine = RegExp(r'^\s*(#\d+|<asynchronous suspension>)');

  static List<StackFrame> parse(String text) {
    final frames = <StackFrame>[];
    for (final raw in text.split('\n')) {
      final line = raw.trimRight();
      final m = _location.firstMatch(line);
      if (m == null && !_frameLine.hasMatch(line)) continue;
      frames.add(
        StackFrame(
          line.trim(),
          m == null
              ? null
              : SourceLocation(
                  uri: m.group(1)!,
                  line: int.parse(m.group(2)!),
                  column: m.group(3) == null ? null : int.parse(m.group(3)!),
                ),
        ),
      );
    }
    return frames;
  }
}
