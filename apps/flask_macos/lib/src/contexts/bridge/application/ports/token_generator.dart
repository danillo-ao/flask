abstract interface class TokenGenerator {
  /// 32 cryptographically random bytes, base64url.
  String generate();
}
