import '../../../../shared_kernel/domain/session_id.dart';

/// A VM Service RPC failed (error response from the VM).
final class VmCallException implements Exception {
  const VmCallException({
    required this.code,
    required this.message,
    this.details,
  });
  final int code;
  final String message;
  final String? details;
  @override
  String toString() => 'VmCallException($code): $message';
}

/// Raw access to the session's single VM Service connection, for tools that
/// need streams and calls beyond the session lifecycle. Payloads are the VM's
/// JSON maps, so no `package:vm_service` type crosses the context boundary.
/// Every outgoing method goes through the forbidden-methods guard.
abstract interface class VmChannel {
  /// `streamListen`; listening twice to the same stream is not an error.
  Future<void> listenStream(String stream);

  /// Events of [stream] as the VM sent them (the `Event` object).
  Stream<Map<String, Object?>> streamEvents(String stream);

  /// Throws [VmCallException] when the VM answers with an error.
  Future<Map<String, Object?>> call(
    String method, [
    Map<String, Object?> params = const {},
  ]);
}

/// Published by Session: the channel of a connected session.
abstract interface class VmChannels {
  /// `null` unless the session is connected.
  VmChannel? channelOf(SessionId id);
}
