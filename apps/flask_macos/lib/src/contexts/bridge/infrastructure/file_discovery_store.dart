import 'dart:convert';
import 'dart:io';

import '../application/ports/discovery_file_store.dart';

class FileDiscoveryStore implements DiscoveryFileStore {
  FileDiscoveryStore({Directory? directory})
    : _directory = directory ?? _defaultDirectory();

  final Directory _directory;

  static Directory _defaultDirectory() {
    final home = Platform.environment['HOME'];
    if (home == null || home.isEmpty) {
      throw StateError('HOME is not set');
    }
    return Directory('$home/Library/Application Support/Flask');
  }

  File get _file => File('${_directory.path}/bridge.json');

  @override
  Future<void> publish({
    required int protocolVersion,
    required int port,
    required String token,
  }) async {
    if (!_directory.existsSync()) {
      await _directory.create(recursive: true);
      await Process.run('chmod', ['700', _directory.path]);
    }
    // Temp file gets 0600 before any content is written, then atomic rename.
    final tmp = File('${_file.path}.$pid.tmp');
    await tmp.create();
    await Process.run('chmod', ['600', tmp.path]);
    await tmp.writeAsString(
      jsonEncode({
        'protocolVersion': protocolVersion,
        'port': port,
        'token': token,
        'pid': pid,
      }),
      flush: true,
    );
    await tmp.rename(_file.path);
  }

  @override
  Future<void> retire() async {
    try {
      final data = jsonDecode(await _file.readAsString());
      if (data is Map<String, Object?> && data['pid'] == pid) {
        await _file.delete();
      }
    } on Object {
      // Missing or corrupt file: nothing of ours to remove.
    }
  }
}
