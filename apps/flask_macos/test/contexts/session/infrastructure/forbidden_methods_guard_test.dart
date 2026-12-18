import 'package:flask_macos/src/contexts/session/infrastructure/forbidden_methods_guard.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('SPEC-0002 CA-10: every forbidden method is rejected by the guard', () {
    expect(forbiddenVmServiceMethods, hasLength(12));
    for (final m in forbiddenVmServiceMethods) {
      expect(
        () => assertVmServiceMethodAllowed(m),
        throwsA(isA<ForbiddenVmServiceMethodError>()),
        reason: m,
      );
    }
  });

  test('SPEC-0002 CA-10: handshake and read methods pass the guard', () {
    for (final m in ['getVersion', 'getVM', 'streamListen', 'getIsolate']) {
      assertVmServiceMethodAllowed(m);
    }
  });
}
