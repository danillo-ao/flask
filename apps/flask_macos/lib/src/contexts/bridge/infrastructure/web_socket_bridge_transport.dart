import 'dart:async';
import 'dart:convert';
import 'dart:io';

import '../application/ports/bridge_transport.dart';

const int maxFrameBytes = 1048576;

class WebSocketBridgeTransport implements BridgeTransport {
  HttpServer? _server;
  final _incoming = StreamController<BridgeChannel>();
  final _sockets = <WebSocket>{};

  @override
  Stream<BridgeChannel> get incoming => _incoming.stream;

  @override
  Future<int> start() async {
    final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
    _server = server;
    server.listen(_handle);
    return server.port;
  }

  Future<void> _handle(HttpRequest request) async {
    if (request.uri.path != '/bridge') {
      request.response.statusCode = HttpStatus.notFound;
      await request.response.close();
      return;
    }
    if (request.headers.value('origin') != null) {
      request.response.statusCode = HttpStatus.forbidden;
      await request.response.close();
      return;
    }
    if (!WebSocketTransformer.isUpgradeRequest(request)) {
      request.response.statusCode = HttpStatus.badRequest;
      await request.response.close();
      return;
    }
    final socket = await WebSocketTransformer.upgrade(request);
    _sockets.add(socket);
    final channel = _SocketChannel(socket, () => _sockets.remove(socket));
    if (_incoming.isClosed) {
      await channel.close();
    } else {
      _incoming.add(channel);
    }
  }

  @override
  Future<void> stop() async {
    await _server?.close(force: true);
    _server = null;
    for (final s in _sockets.toList()) {
      await s.close(WebSocketStatus.goingAway);
    }
    _sockets.clear();
    unawaited(_incoming.close()); // done only after a listener drains it
  }
}

class _SocketChannel implements BridgeChannel {
  _SocketChannel(this._socket, this._onDone) {
    _socket.listen(
      _onData,
      onDone: _finish,
      onError: (Object _) => _finish(),
      cancelOnError: true,
    );
  }

  final WebSocket _socket;
  final void Function() _onDone;
  final _messages = StreamController<JsonObject>();
  bool _closed = false;

  @override
  Stream<JsonObject> get messages => _messages.stream;

  void _onData(Object? data) {
    if (data is! String) return _violate(WebSocketStatus.policyViolation);
    if (utf8.encode(data).length > maxFrameBytes) {
      return _violate(WebSocketStatus.messageTooBig);
    }
    try {
      final json = jsonDecode(data);
      if (json is! Map<String, Object?>) {
        return _violate(WebSocketStatus.policyViolation);
      }
      _messages.add(json);
    } on FormatException {
      _violate(WebSocketStatus.policyViolation);
    }
  }

  void _violate(int code) {
    _closed = true;
    unawaited(_socket.close(code));
    _finish();
  }

  void _finish() {
    _onDone();
    if (!_messages.isClosed) unawaited(_messages.close());
  }

  @override
  void send(JsonObject message) {
    if (_closed) return;
    _socket.add(jsonEncode(message));
  }

  @override
  Future<void> close() async {
    if (_closed) return;
    _closed = true;
    await _socket.close(WebSocketStatus.normalClosure);
    _finish();
  }
}
