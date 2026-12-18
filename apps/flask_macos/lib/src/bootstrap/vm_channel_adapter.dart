import '../contexts/console/infrastructure/raw_vm_channel.dart';
import '../contexts/session/public.dart';
import '../shared_kernel/domain/session_id.dart';

/// Hands Session's published channel to Console as its own port, so neither
/// context imports the other's internals.
RawVmChannel? rawChannelOf(VmChannels sessions, SessionId id) {
  final channel = sessions.channelOf(id);
  return channel == null ? null : _Adapter(channel);
}

final class _Adapter implements RawVmChannel {
  _Adapter(this._channel);
  final VmChannel _channel;

  @override
  Future<void> listenStream(String stream) => _channel.listenStream(stream);

  @override
  Stream<Map<String, Object?>> streamEvents(String stream) =>
      _channel.streamEvents(stream);

  @override
  Future<Map<String, Object?>> call(
    String method, [
    Map<String, Object?> params = const {},
  ]) async {
    try {
      return await _channel.call(method, params);
    } on VmCallException catch (e) {
      throw RawVmCallException(e.message, details: e.details);
    }
  }
}
