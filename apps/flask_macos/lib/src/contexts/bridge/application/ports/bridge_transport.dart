typedef JsonObject = Map<String, Object?>;

/// Server side of the bridge (infrastructure: dart:io HttpServer + WebSocket).
/// Owns transport rules: 127.0.0.1 only, HTTP 403 on `Origin`, 1 MiB frame
/// limit, JSON parsing. Malformed JSON, arrays (batches) and oversized frames
/// close the channel; they never reach [BridgeChannel.messages].
abstract interface class BridgeTransport {
  /// Binds 127.0.0.1:0 and returns the bound port.
  Future<int> start();

  /// One channel per accepted WebSocket upgrade.
  Stream<BridgeChannel> get incoming;

  Future<void> stop();
}

abstract interface class BridgeChannel {
  /// Decoded JSON-RPC objects. Completes when the connection closes.
  Stream<JsonObject> get messages;

  void send(JsonObject message);

  /// Closes the connection. Idempotent.
  Future<void> close();
}
