import 'dart:ui' show AppExitResponse;

import 'package:flutter/material.dart';

import '../contexts/bridge/application/bridge_service.dart';
import '../contexts/bridge/infrastructure/file_discovery_store.dart';
import '../contexts/bridge/infrastructure/secure_token_generator.dart';
import '../contexts/bridge/infrastructure/web_socket_bridge_transport.dart';
import '../contexts/bridge/presentation/bridge_status_indicator.dart';
import '../contexts/session/application/session_service.dart';
import '../contexts/session/infrastructure/vm_service_gateway_impl.dart';
import '../contexts/session/presentation/sessions_sidebar.dart';
import '../shared_kernel/domain/event_bus.dart';
import 'system_clock.dart';

Future<void> bootstrap() async {
  WidgetsFlutterBinding.ensureInitialized();
  final bus = EventBus();
  final sessions = SessionService(
    gateway: const VmServiceGatewayImpl(),
    clock: const SystemClock(),
    bus: bus,
  )..start();
  final bridge = BridgeService(
    transport: WebSocketBridgeTransport(),
    discovery: FileDiscoveryStore(),
    tokens: SecureTokenGenerator(),
    clock: const SystemClock(),
    bus: bus,
    flaskVersion: '0.1.0',
  );
  await bridge.start();
  runApp(_FlaskApp(bridge, sessions));
}

class _FlaskApp extends StatefulWidget {
  const _FlaskApp(this.bridge, this.sessions);
  final BridgeService bridge;
  final SessionService sessions;

  @override
  State<_FlaskApp> createState() => _FlaskAppState();
}

class _FlaskAppState extends State<_FlaskApp> {
  late final AppLifecycleListener _lifecycle = AppLifecycleListener(
    // Removes bridge.json before exit (SPEC-0001 CA-02).
    onExitRequested: () async {
      await widget.bridge.stop();
      return AppExitResponse.exit;
    },
  );

  @override
  void dispose() {
    _lifecycle.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => MaterialApp(
    title: 'Flask',
    theme: ThemeData.dark(),
    home: Scaffold(
      body: Column(
        children: [
          Expanded(
            child: SessionsSidebar(
              query: widget.sessions,
              commands: widget.sessions,
            ),
          ),
          Align(
            alignment: Alignment.bottomRight,
            child: Padding(
              padding: const EdgeInsets.all(8),
              child: BridgeStatusIndicator(query: widget.bridge),
            ),
          ),
        ],
      ),
    ),
  );
}
