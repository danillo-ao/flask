import 'dart:async';

/// Time port. Production: bootstrap/system_clock.dart. Tests: hand-written fake.
abstract interface class Clock {
  DateTime now();

  /// One-shot timer; tests control when it fires.
  Timer timer(Duration duration, void Function() callback);
}
