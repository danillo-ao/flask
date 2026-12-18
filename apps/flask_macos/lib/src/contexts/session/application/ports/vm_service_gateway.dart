import '../../../../shared_kernel/domain/isolate_ref.dart';
import '../read_models/vm_channel.dart';

/// Isolate lifecycle as seen on the VM Service `Isolate` stream.
sealed class VmIsolateEvent {
  const VmIsolateEvent();
}

final class VmIsolateStarted extends VmIsolateEvent {
  const VmIsolateStarted(this.isolate);
  final IsolateRef isolate;
}

final class VmIsolateExited extends VmIsolateEvent {
  const VmIsolateExited(this.isolateId);
  final String isolateId;
}

/// Hot reload finished on the isolate.
final class VmIsolateReloaded extends VmIsolateEvent {
  const VmIsolateReloaded(this.isolate);
  final IsolateRef isolate;
}

/// Result of handshake steps 1-4 (SPEC-0002 section 7).
final class VmHandshake {
  const VmHandshake({required this.protocolVersion, required this.isolates});

  /// "major.minor" from getVersion.
  final String protocolVersion;

  /// Non-system isolates from getVM, in start order.
  final List<IsolateRef> isolates;
}

/// Result of handshake steps 5-6 for the main isolate.
final class VmIsolateProbe {
  const VmIsolateProbe({
    required this.runnable,
    required this.debugServiceExtensions,
  });
  final bool runnable;

  /// `ext.flutter.debugPaint` registered on the isolate => debug build.
  final bool debugServiceExtensions;
}

/// Failure to connect; [reason] is shown to the user.
final class VmServiceConnectionException implements Exception {
  const VmServiceConnectionException(this.reason);
  final String reason;
  @override
  String toString() => 'VmServiceConnectionException: $reason';
}

/// One live connection to a target app. Never exposes execution control.
abstract interface class VmServiceConnection implements VmChannel {
  Stream<VmIsolateEvent> get isolateEvents;

  /// Completes when the socket closes, by the remote side or by [close].
  Future<void> get closed;

  Future<VmIsolateProbe> probeIsolate(String isolateId);
  Future<void> close();
}

abstract interface class VmServiceGateway {
  /// Opens the WebSocket on [uri] (already normalized `ws(s)://.../ws`),
  /// runs getVersion, getVM and streamListen('Isolate').
  /// Throws [VmServiceConnectionException] on failure. The caller owns the
  /// timeout; on timeout it closes the returned connection if any.
  Future<(VmServiceConnection, VmHandshake)> connect(String uri);
}
