/// Levels follow `package:logging` values (SPEC-0003 section 5).
enum LogLevel {
  finest(300),
  finer(400),
  fine(500),
  config(700),
  info(800),
  warning(900),
  severe(1000),
  shout(1200);

  const LogLevel(this.value);
  final int value;

  /// Rounds down to the nearest known level; below `finest` clamps to it.
  static LogLevel fromValue(int value) {
    var result = LogLevel.finest;
    for (final l in values) {
      if (l.value <= value) result = l;
    }
    return result;
  }
}
