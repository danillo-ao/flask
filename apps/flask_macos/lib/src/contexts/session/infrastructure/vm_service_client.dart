import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:vm_service/vm_service.dart' as vm;

import '../../../shared_kernel/domain/isolate_ref.dart';
import '../application/ports/vm_service_gateway.dart';
import '../application/read_models/vm_channel.dart';
import 'forbidden_methods_guard.dart';

/// One VM Service connection per session, shared by all tools.
/// The only place that touches `package:vm_service` (anticorruption layer).
final class VmServiceClient implements VmServiceConnection {
  VmServiceClient._(this._socket, this._service, this._events) {
    _socket.done.then<void>((_) {}, onError: (Object _) {}).then((_) {
      if (!_closed.isCompleted) _closed.complete();
    });
  }

  /// Opens the socket. [onMethod] observes every outgoing method name
  /// (after the guard accepted it); used by tests.
  static Future<VmServiceClient> open(
    String uri, {
    void Function(String method)? onMethod,
  }) async {
    final socket = await WebSocket.connect(uri);
    late final vm.VmService service;
    service = vm.VmService(
      socket.map<String>((m) => m is String ? m : utf8.decode(m as List<int>)),
      (message) {
        final method = (jsonDecode(message) as Map<String, Object?>)['method'];
        if (method is String) {
          assertVmServiceMethodAllowed(method);
          onMethod?.call(method);
        }
        socket.add(message);
      },
    );
    final controller = StreamController<VmIsolateEvent>.broadcast();
    service.onIsolateEvent.listen((e) async {
      final iso = e.isolate;
      switch (e.kind) {
        case vm.EventKind.kIsolateStart when iso != null:
          controller.add(VmIsolateStarted(_ref(iso)));
        case vm.EventKind.kIsolateExit when iso != null:
          controller.add(VmIsolateExited(iso.id!));
        case vm.EventKind.kIsolateReload:
          if (iso != null) {
            controller.add(VmIsolateReloaded(_ref(iso)));
            break;
          }
          // Newer VMs report reloads per isolate group, not per isolate.
          final groupId = e.isolateGroup?.id;
          try {
            for (final i
                in (await service.getVM()).isolates ??
                    const <vm.IsolateRef>[]) {
              if (i.isolateGroupId == groupId && !controller.isClosed) {
                controller.add(VmIsolateReloaded(_ref(i)));
              }
            }
          } on Object {
            // Socket closed meanwhile; nothing to report.
          }
      }
    });
    return VmServiceClient._(socket, service, controller);
  }

  static IsolateRef _ref(vm.IsolateRef i) =>
      IsolateRef(id: i.id!, name: i.name ?? '');

  final WebSocket _socket;
  final vm.VmService _service;
  final StreamController<VmIsolateEvent> _events;
  final _closed = Completer<void>();

  @override
  Stream<VmIsolateEvent> get isolateEvents => _events.stream;

  @override
  Future<void> get closed => _closed.future;

  /// Handshake steps 2-4.
  Future<VmHandshake> handshake() async {
    final version = await _service.getVersion();
    final machine = await _service.getVM();
    await _service.streamListen(vm.EventStreams.kIsolate);
    return VmHandshake(
      protocolVersion: '${version.major}.${version.minor}',
      isolates: [
        for (final i in machine.isolates ?? const <vm.IsolateRef>[]) _ref(i),
      ],
    );
  }

  @override
  Future<VmIsolateProbe> probeIsolate(String isolateId) async {
    final isolate = await _service.getIsolate(isolateId);
    return VmIsolateProbe(
      runnable: isolate.runnable ?? false,
      debugServiceExtensions:
          isolate.extensionRPCs?.contains('ext.flutter.debugPaint') ?? false,
    );
  }

  @override
  Future<void> listenStream(String stream) async {
    try {
      await _service.streamListen(stream);
    } on vm.RPCError catch (e) {
      if (e.code != vm.RPCErrorKind.kStreamAlreadySubscribed.code) rethrow;
    }
  }

  @override
  Stream<Map<String, Object?>> streamEvents(String stream) =>
      _service.onEvent(stream).map((e) => e.json ?? const {});

  @override
  Future<Map<String, Object?>> call(
    String method, [
    Map<String, Object?> params = const {},
  ]) async {
    try {
      final r = await _service.callMethod(method, args: params);
      return r.json ?? const {};
    } on vm.RPCError catch (e) {
      throw VmCallException(
        code: e.code,
        message: e.message,
        details: e.details,
      );
    }
  }

  @override
  Future<void> close() async {
    await _socket.close();
    await _service.dispose();
    await _events.close();
    if (!_closed.isCompleted) _closed.complete();
  }
}
