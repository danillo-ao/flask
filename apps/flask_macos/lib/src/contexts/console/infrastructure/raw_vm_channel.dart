import '../../../shared_kernel/domain/session_id.dart';

/// The VM Service RPC answered with an error.
final class RawVmCallException implements Exception {
  const RawVmCallException(this.message, {this.details});
  final String message;
  final String? details;
  @override
  String toString() => 'RawVmCallException: $message';
}

/// The session's shared VM Service connection as JSON maps. Bootstrap adapts
/// Session's published `VmChannel` to it, so Console never imports Session
/// internals.
abstract interface class RawVmChannel {
  Future<void> listenStream(String stream);
  Stream<Map<String, Object?>> streamEvents(String stream);

  /// Throws [RawVmCallException] on an RPC error.
  Future<Map<String, Object?>> call(
    String method, [
    Map<String, Object?> params = const {},
  ]);
}

typedef RawVmChannelLookup = RawVmChannel? Function(SessionId id);
