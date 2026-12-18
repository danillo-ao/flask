import 'dart:ui' show AppExitResponse;

import 'package:flutter/material.dart';

import '../contexts/bridge/application/bridge_service.dart';
import '../contexts/bridge/infrastructure/file_discovery_store.dart';
import '../contexts/bridge/infrastructure/secure_token_generator.dart';
import '../contexts/bridge/infrastructure/web_socket_bridge_transport.dart';
import '../contexts/bridge/presentation/bridge_status_indicator.dart';
import '../contexts/console/application/console_service.dart';
import '../contexts/console/infrastructure/vm_console_gateway.dart';
import '../contexts/console/presentation/console_panel.dart';
import '../contexts/session/application/session_service.dart';
import '../contexts/session/public.dart' show SessionsSnapshot;
import '../contexts/session/infrastructure/vm_service_gateway_impl.dart';
import '../contexts/session/presentation/sessions_sidebar.dart';
import '../shared_kernel/domain/event_bus.dart';
import 'system_clock.dart';
import 'vm_channel_adapter.dart';

Future<void> bootstrap() async {
  WidgetsFlutterBinding.ensureInitialized();
  final bus = EventBus();
  final sessions = SessionService(
    gateway: const VmServiceGatewayImpl(),
    clock: const SystemClock(),
    bus: bus,
  )..start();
  final console = ConsoleService(
    gateway: VmConsoleGateway((id) => rawChannelOf(sessions, id)),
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
  runApp(_FlaskApp(bridge, sessions, console));
}

class _FlaskApp extends StatefulWidget {
  const _FlaskApp(this.bridge, this.sessions, this.console);
  final BridgeService bridge;
  final SessionService sessions;
  final ConsoleService console;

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
          Expanded(
            flex: 2,
            child: StreamBuilder<SessionsSnapshot>(
              stream: widget.sessions.changes,
              initialData: widget.sessions.current,
              builder: (context, snap) => ConsolePanel(
                sessionId: snap.data?.activeId,
                query: widget.console,
                commands: widget.console,
              ),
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
