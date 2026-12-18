import 'dart:async';

import 'ports/bridge_transport.dart';

/// Outgoing request correlation by id over a [BridgeChannel].
final class JsonRpcPeer {
  JsonRpcPeer(this._channel);

  final BridgeChannel _channel;
  int _nextId = 1;
  final Map<int, Completer<JsonObject>> _pending = {};

  Future<JsonObject> request(String method, [JsonObject? params]) {
    final id = _nextId++;
    final completer = Completer<JsonObject>();
    _pending[id] = completer;
    _channel.send({
      'jsonrpc': '2.0',
      'id': id,
      'method': method,
      'params': ?params,
    });
    return completer.future;
  }

  /// Consumes [message] if it is a response to one of our requests.
  /// Errors complete the future with an error.
  bool handleResponse(JsonObject message) {
    if (message.containsKey('method')) return false;
    final id = message['id'];
    final completer = id is int ? _pending.remove(id) : null;
    if (completer == null) return true;
    final error = message['error'];
    if (error != null) {
      completer.completeError(StateError('JSON-RPC error: $error'));
    } else {
      final result = message['result'];
      completer.complete(result is Map<String, Object?> ? result : const {});
    }
    return true;
  }

  void failAll() {
    for (final c in _pending.values) {
      c.completeError(StateError('channel closed'));
    }
    _pending.clear();
  }
}
