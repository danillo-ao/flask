import 'dart:async';

import '../../../shared_kernel/domain/clock.dart';
import '../../../shared_kernel/domain/event_bus.dart';
import '../../../shared_kernel/domain/session_id.dart';
import '../domain/events/bridge_events.dart';
import '../domain/model/ide_debug_session.dart';
import '../domain/model/ide_link.dart';
import 'json_rpc_peer.dart';
import 'ports/bridge_transport.dart';
import 'ports/discovery_file_store.dart';
import 'ports/token_generator.dart';
import 'read_models/bridge_status.dart';

const bridgeProtocolVersion = 1;
const _helloTimeout = Duration(seconds: 5);

class _Link {
  _Link(this.channel, this.link) : peer = JsonRpcPeer(channel);
  final BridgeChannel channel;
  final IdeLink link;
  final JsonRpcPeer peer;
  Timer? helloTimer;
}

class BridgeService implements BridgeStatusQuery {
  BridgeService({
    required this._transport,
    required this._discovery,
    required this._tokens,
    required this._clock,
    required this._bus,
    required this._flaskVersion,
  });

  final BridgeTransport _transport;
  final DiscoveryFileStore _discovery;
  final TokenGenerator _tokens;
  final Clock _clock;
  final EventBus _bus;
  final String _flaskVersion;

  late String _token;
  int _nextLinkId = 1;
  final List<_Link> _links = [];
  final Map<SessionId, _Link> _owners = {};
  StreamSubscription<BridgeChannel>? _incomingSub;
  StreamSubscription<SourceLocationRequested>? _locationSub;
  final _changes = StreamController<BridgeStatus>.broadcast();
  BridgeVersionIssue _versionIssue = BridgeVersionIssue.none;

  /// start transport, publish discovery file, begin accepting links.
  Future<void> start() async {
    final port = await _transport.start();
    _token = _tokens.generate();
    await _discovery.publish(
      protocolVersion: bridgeProtocolVersion,
      port: port,
      token: _token,
    );
    _incomingSub = _transport.incoming.listen(_onChannel);
    _locationSub = _bus.on<SourceLocationRequested>().listen(_onOpenLocation);
  }

  /// retire discovery file, close links (emitting IdeLinkLost/IdeSessionEnded), stop transport.
  Future<void> stop() async {
    await _discovery.retire();
    await _incomingSub?.cancel();
    await _locationSub?.cancel();
    for (final l in List.of(_links)) {
      _dropLink(l);
      await l.channel.close();
    }
    await _transport.stop();
  }

  @override
  BridgeStatus get current => BridgeStatus(
    links: [
      for (final l in _links)
        if (l.link.state == IdeLinkState.connected)
          IdeLinkInfo(
            linkId: l.link.linkId,
            ideName: l.link.ideName ?? '',
            workspaceFolders: l.link.workspaceFolders,
          ),
    ],
    versionIssue: _versionIssue,
  );

  @override
  Stream<BridgeStatus> get changes => _changes.stream;

  void _emitStatus() {
    if (!_changes.isClosed) _changes.add(current);
  }

  void _onChannel(BridgeChannel channel) {
    final l = _Link(channel, IdeLink(linkId: 'link-${_nextLinkId++}'));
    _links.add(l);
    l.helloTimer = _clock.timer(_helloTimeout, () {
      if (l.link.state == IdeLinkState.authenticating) channel.close();
    });
    channel.messages.listen(
      (m) => _onMessage(l, m),
      onDone: () => _dropLink(l),
      onError: (Object _) => channel.close(),
    );
  }

  void _onMessage(_Link l, JsonObject m) {
    if (l.peer.handleResponse(m)) return;
    if (l.link.state == IdeLinkState.authenticating) {
      _onHello(l, m);
      return;
    }
    final params = m['params'];
    final p = params is Map<String, Object?>
        ? params
        : const <String, Object?>{};
    switch (m['method']) {
      case 'session.started':
        _onSessionStarted(l, p);
      case 'session.vmServiceAvailable':
        _onVmServiceAvailable(l, p);
      case 'session.ended':
        _onSessionEnded(l, p);
      default:
        if (m.containsKey('id')) {
          _sendError(l, m['id'], -32601, 'Method not found');
        }
    }
  }

  void _sendError(_Link l, Object? id, int code, String message) {
    l.channel.send({
      'jsonrpc': '2.0',
      'id': id,
      'error': {'code': code, 'message': message},
    });
  }

  Future<void> _onHello(_Link l, JsonObject m) async {
    final id = m['id'];
    final params = m['params'];
    if (m['method'] != 'bridge.hello' ||
        id == null ||
        params is! Map<String, Object?>) {
      await l.channel.close();
      return;
    }
    final token = params['token'];
    final version = params['protocolVersion'];
    final ide = params['ide'];
    final folders = params['workspaceFolders'];
    if (token is! String ||
        version is! int ||
        ide is! Map<String, Object?> ||
        folders is! List<Object?>) {
      _sendError(l, id, -32602, 'Invalid params');
      await l.channel.close();
      return;
    }
    final outcome = l.link.authenticate(
      token: token,
      expectedToken: _token,
      protocolVersion: version,
      expectedProtocolVersion: bridgeProtocolVersion,
      ideName: '${ide['name'] ?? ''}',
      ideVersion: '${ide['version'] ?? ''}',
      workspaceFolders: [for (final f in folders) '$f'],
    );
    switch (outcome) {
      case HelloOutcome.invalidToken:
        _sendError(l, id, -32001, 'Invalid token');
        await l.channel.close();
      case HelloOutcome.clientOlder:
      case HelloOutcome.clientNewer:
        _versionIssue = outcome == HelloOutcome.clientOlder
            ? BridgeVersionIssue.extensionOutdated
            : BridgeVersionIssue.flaskOutdated;
        _emitStatus();
        _sendError(l, id, -32002, 'Incompatible protocol version');
        await l.channel.close();
      case HelloOutcome.accepted:
        l.helloTimer?.cancel();
        _versionIssue = BridgeVersionIssue.none;
        l.channel.send({
          'jsonrpc': '2.0',
          'id': id,
          'result': {'flaskVersion': _flaskVersion},
        });
        _bus.publish(
          IdeLinkEstablished(occurredAt: _clock.now(), linkId: l.link.linkId),
        );
        _emitStatus();
        await _syncSessions(l);
    }
  }

  Future<void> _syncSessions(_Link l) async {
    try {
      final result = await l.peer.request('ide.listSessions');
      final list = result['sessions'];
      if (list is! List<Object?>) return;
      for (final s in list) {
        if (s is Map<String, Object?>) {
          _registerSession(l, s);
          final uri = s['vmServiceUri'];
          if (uri is String) _assignUri(l, s['sessionId'], uri);
        }
      }
    } on StateError {
      // Channel closed or the extension answered with an error; nothing to sync.
    }
  }

  void _onSessionStarted(_Link l, Map<String, Object?> p) =>
      _registerSession(l, p);

  /// Registers a session; ignores duplicates, including ids owned by other links.
  void _registerSession(_Link l, Map<String, Object?> p) {
    final id = p['sessionId'];
    final name = p['name'];
    final folder = p['workspaceFolder'];
    if (id is! String || name is! String) return;
    final sid = SessionId(id);
    if (_owners.containsKey(sid)) return;
    if (!l.link.addSession(
      IdeDebugSession(
        sessionId: sid,
        name: name,
        workspaceFolder: folder is String ? folder : null,
      ),
    )) {
      return;
    }
    _owners[sid] = l;
    _bus.publish(
      IdeSessionStarted(
        occurredAt: _clock.now(),
        sessionId: sid,
        name: name,
        workspaceFolder: folder is String ? folder : null,
      ),
    );
  }

  void _onVmServiceAvailable(_Link l, Map<String, Object?> p) {
    final uri = p['vmServiceUri'];
    if (uri is String) _assignUri(l, p['sessionId'], uri);
  }

  void _assignUri(_Link l, Object? id, String uri) {
    if (id is! String) return;
    final session = l.link.session(SessionId(id));
    if (session == null) return;
    final firstTime = session.vmServiceUri == null;
    // A different second URI is ignored (invariant); same value is a no-op.
    if (!session.assignVmServiceUri(uri) || !firstTime) return;
    _bus.publish(
      VmServiceUriReceived(
        occurredAt: _clock.now(),
        sessionId: session.sessionId,
        uri: uri,
      ),
    );
  }

  void _onSessionEnded(_Link l, Map<String, Object?> p) {
    final id = p['sessionId'];
    if (id is! String) return;
    final sid = SessionId(id);
    if (l.link.removeSession(sid) == null) return;
    _owners.remove(sid);
    _bus.publish(IdeSessionEnded(occurredAt: _clock.now(), sessionId: sid));
  }

  void _dropLink(_Link l) {
    l.helloTimer?.cancel();
    l.peer.failAll();
    _links.remove(l);
    final wasConnected = l.link.state == IdeLinkState.connected;
    for (final s in l.link.close()) {
      _owners.remove(s.sessionId);
      _bus.publish(
        IdeSessionEnded(occurredAt: _clock.now(), sessionId: s.sessionId),
      );
    }
    if (wasConnected) {
      _bus.publish(
        IdeLinkLost(occurredAt: _clock.now(), linkId: l.link.linkId),
      );
      _emitStatus();
    }
  }

  void _onOpenLocation(SourceLocationRequested e) {
    final sid = e.sessionId;
    final owner = sid == null ? null : _owners[sid];
    if (owner == null) return;
    final loc = e.location;
    owner.peer
        .request('ide.openLocation', {
          'uri': loc.uri,
          'line': loc.line,
          if (loc.column != null) 'column': loc.column,
        })
        .then<void>((_) {}, onError: (Object _) {});
  }
}
