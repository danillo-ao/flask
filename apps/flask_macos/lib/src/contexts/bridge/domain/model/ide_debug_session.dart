import '../../../../shared_kernel/domain/session_id.dart';

final class IdeDebugSession {
  IdeDebugSession({
    required this.sessionId,
    required this.name,
    this.workspaceFolder,
    this._vmServiceUri,
  });

  final SessionId sessionId;
  final String name;
  final String? workspaceFolder;
  String? _vmServiceUri;

  String? get vmServiceUri => _vmServiceUri;

  /// Assigns the URI at most once. Returns false when a different second value
  /// was ignored, so the caller can log it. Re-sending the same value is a no-op
  /// and returns true.
  bool assignVmServiceUri(String uri) {
    final current = _vmServiceUri;
    if (current == null) {
      _vmServiceUri = uri;
      return true;
    }
    return current == uri;
  }
}
