import 'dart:convert';
import 'dart:math';

import '../application/ports/token_generator.dart';

class SecureTokenGenerator implements TokenGenerator {
  SecureTokenGenerator([Random? random]) : _random = random ?? Random.secure();

  final Random _random;

  @override
  String generate() {
    final bytes = List<int>.generate(32, (_) => _random.nextInt(256));
    return base64UrlEncode(bytes).replaceAll('=', '');
  }
}
