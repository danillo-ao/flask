import 'dart:async';

import '../shared_kernel/domain/clock.dart';

final class SystemClock implements Clock {
  const SystemClock();
  @override
  DateTime now() => DateTime.now();
  @override
  Timer timer(Duration duration, void Function() callback) =>
      Timer(duration, callback);
}
