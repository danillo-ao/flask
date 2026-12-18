import 'package:flask_macos/src/contexts/bridge/domain/model/ide_debug_session.dart';
import 'package:flask_macos/src/contexts/bridge/domain/model/ide_link.dart';
import 'package:flask_macos/src/shared_kernel/domain/session_id.dart';
import 'package:flutter_test/flutter_test.dart';

HelloOutcome hello(IdeLink l, {String token = 't', int version = 1}) =>
    l.authenticate(
      token: token,
      expectedToken: 't',
      protocolVersion: version,
      expectedProtocolVersion: 1,
      ideName: 'VS Code',
      ideVersion: '1',
      workspaceFolders: const ['file:///w'],
    );

void main() {
  test('SPEC-0001 CA-03: wrong token keeps link authenticating', () {
    final l = IdeLink(linkId: 'a');
    expect(hello(l, token: 'x'), HelloOutcome.invalidToken);
    expect(l.state, IdeLinkState.authenticating);
  });

  test('SPEC-0001 CA-05: protocol version mismatch is rejected by side', () {
    expect(hello(IdeLink(linkId: 'a'), version: 0), HelloOutcome.clientOlder);
    expect(hello(IdeLink(linkId: 'a'), version: 2), HelloOutcome.clientNewer);
  });

  test('SPEC-0001 CA-08: closing ends all sessions', () {
    final l = IdeLink(linkId: 'a');
    expect(hello(l), HelloOutcome.accepted);
    l.addSession(IdeDebugSession(sessionId: const SessionId('1'), name: 'a'));
    l.addSession(IdeDebugSession(sessionId: const SessionId('2'), name: 'b'));
    expect(l.close(), hasLength(2));
    expect(l.state, IdeLinkState.closed);
    expect(l.sessions, isEmpty);
    expect(l.close(), isEmpty);
  });

  test(
    'SPEC-0001 CA-07: vmServiceUri assigned once, different value ignored',
    () {
      final s = IdeDebugSession(sessionId: const SessionId('1'), name: 'a');
      expect(s.assignVmServiceUri('ws://a'), isTrue);
      expect(s.assignVmServiceUri('ws://b'), isFalse);
      expect(s.vmServiceUri, 'ws://a');
    },
  );
}
