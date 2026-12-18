import '../../../../shared_kernel/domain/result.dart';

/// VM Service address, normalized to `ws(s)://host[:port]/<auth>/ws`.
/// Only local hosts are accepted (SPEC-0002 section 5).
final class VmServiceUri {
  const VmServiceUri._(this.value);
  final String value;

  static const _localHosts = {'127.0.0.1', 'localhost', '::1'};

  static Result<VmServiceUri, String> parse(String raw) {
    final Uri uri;
    try {
      uri = Uri.parse(raw.trim());
    } on FormatException {
      return const Err('URI inválida');
    }
    final scheme = switch (uri.scheme) {
      'ws' || 'http' => 'ws',
      'wss' || 'https' => 'wss',
      _ => null,
    };
    if (scheme == null || uri.host.isEmpty) return const Err('URI inválida');
    if (!_localHosts.contains(uri.host)) return const Err('host não local');
    final path = uri.path.replaceAll(RegExp(r'/+$'), '');
    final wsPath = path.endsWith('/ws') ? path : '$path/ws';
    final host = uri.host.contains(':') ? '[${uri.host}]' : uri.host;
    final port = uri.hasPort ? ':${uri.port}' : '';
    return Ok(VmServiceUri._('$scheme://$host$port$wsPath'));
  }

  @override
  bool operator ==(Object other) =>
      other is VmServiceUri && other.value == value;
  @override
  int get hashCode => value.hashCode;
  @override
  String toString() => value;
}
