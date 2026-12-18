import '../application/ports/vm_service_gateway.dart';
import 'vm_service_client.dart';

final class VmServiceGatewayImpl implements VmServiceGateway {
  /// [onMethod] observes every outgoing VM Service method (tests).
  const VmServiceGatewayImpl({this.onMethod});
  final void Function(String method)? onMethod;

  @override
  Future<(VmServiceConnection, VmHandshake)> connect(String uri) async {
    VmServiceClient? client;
    try {
      client = await VmServiceClient.open(uri, onMethod: onMethod);
      return (client, await client.handshake());
    } catch (e) {
      await client?.close();
      throw VmServiceConnectionException(_reason(e));
    }
  }

  String _reason(Object e) => switch (e) {
    final Exception ex => 'Falha ao conectar no VM Service: $ex',
    _ => 'Falha ao conectar no VM Service: ${e.runtimeType}',
  };
}
