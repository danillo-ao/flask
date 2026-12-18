/// Writes/removes `~/Library/Application Support/Flask/bridge.json`.
abstract interface class DiscoveryFileStore {
  /// Creates the directory (0700) if needed and writes the file (0600) with
  /// `{protocolVersion, port, token, pid}` (pid = this process).
  Future<void> publish({
    required int protocolVersion,
    required int port,
    required String token,
  });

  /// Deletes the file only if its `pid` is this process's.
  Future<void> retire();
}
