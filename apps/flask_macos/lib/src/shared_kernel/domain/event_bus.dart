import 'dart:async';

import 'domain_event.dart';

/// In-memory bus; the only way bounded contexts talk to each other.
final class EventBus {
  final _controller = StreamController<DomainEvent>.broadcast(sync: true);

  void publish(DomainEvent event) => _controller.add(event);

  Stream<T> on<T extends DomainEvent>() =>
      _controller.stream.where((e) => e is T).cast<T>();

  Future<void> dispose() => _controller.close();
}
