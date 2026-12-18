import '../../../../shared_kernel/domain/session_id.dart';
import 'ide_debug_session.dart';

enum IdeLinkState { authenticating, connected, closed }

enum HelloOutcome { accepted, invalidToken, clientOlder, clientNewer }

final class IdeLink {
  IdeLink({required this.linkId});

  final String linkId;
  String? ideName;
  String? ideVersion;
  List<String> workspaceFolders = const [];
  IdeLinkState _state = IdeLinkState.authenticating;
  final Map<SessionId, IdeDebugSession> _sessions = {};

  IdeLinkState get state => _state;
  Iterable<IdeDebugSession> get sessions => _sessions.values;

  /// Validates `bridge.hello`; only [HelloOutcome.accepted] moves the link to connected.
  HelloOutcome authenticate({
    required String token,
    required String expectedToken,
    required int protocolVersion,
    required int expectedProtocolVersion,
    required String ideName,
    required String ideVersion,
    required List<String> workspaceFolders,
  }) {
    if (_state != IdeLinkState.authenticating) return HelloOutcome.invalidToken;
    if (token != expectedToken) return HelloOutcome.invalidToken;
    if (protocolVersion < expectedProtocolVersion) {
      return HelloOutcome.clientOlder;
    }
    if (protocolVersion > expectedProtocolVersion) {
      return HelloOutcome.clientNewer;
    }
    this.ideName = ideName;
    this.ideVersion = ideVersion;
    this.workspaceFolders = List.unmodifiable(workspaceFolders);
    _state = IdeLinkState.connected;
    return HelloOutcome.accepted;
  }

  IdeDebugSession? session(SessionId id) => _sessions[id];

  /// Returns false if the link is not connected or the id is already present.
  bool addSession(IdeDebugSession session) {
    if (_state != IdeLinkState.connected) return false;
    if (_sessions.containsKey(session.sessionId)) return false;
    _sessions[session.sessionId] = session;
    return true;
  }

  IdeDebugSession? removeSession(SessionId id) => _sessions.remove(id);

  /// Closes the link; every session ends. Returns the ended sessions
  /// (empty if already closed).
  List<IdeDebugSession> close() {
    if (_state == IdeLinkState.closed) return const [];
    _state = IdeLinkState.closed;
    final ended = _sessions.values.toList();
    _sessions.clear();
    return ended;
  }
}
