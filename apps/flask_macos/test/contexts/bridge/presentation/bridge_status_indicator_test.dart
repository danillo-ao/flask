import 'dart:async';

import 'package:flask_macos/src/contexts/bridge/application/read_models/bridge_status.dart';
import 'package:flask_macos/src/contexts/bridge/presentation/bridge_status_indicator.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

class _FakeQuery implements BridgeStatusQuery {
  _FakeQuery(this.current);
  final _ctrl = StreamController<BridgeStatus>.broadcast();
  @override
  BridgeStatus current;
  @override
  Stream<BridgeStatus> get changes => _ctrl.stream;
  void emit(BridgeStatus s) => _ctrl.add(current = s);
}

Future<void> _pump(WidgetTester t, _FakeQuery q, {VoidCallback? onHelp}) =>
    t.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: BridgeStatusIndicator(query: q, onInstallHelp: onHelp ?? () {}),
        ),
      ),
    );

const _link = IdeLinkInfo(
  linkId: 'a',
  ideName: 'VS Code',
  workspaceFolders: ['/proj/app'],
);

void main() {
  testWidgets('SPEC-0001 UI: sem links mostra não conectado e ajuda', (
    t,
  ) async {
    var taps = 0;
    await _pump(t, _FakeQuery(const BridgeStatus()), onHelp: () => taps++);
    expect(find.text('VS Code não conectado'), findsOneWidget);
    await t.tap(find.text('Instalar a extensão Flask Bridge'));
    expect(taps, 1);
  });

  testWidgets('SPEC-0001 UI: com link mostra conectado e atualiza', (t) async {
    final q = _FakeQuery(const BridgeStatus());
    await _pump(t, q);
    q.emit(const BridgeStatus(links: [_link]));
    await t.pump();
    expect(find.text('VS Code conectado'), findsOneWidget);
    expect(find.byTooltip('/proj/app'), findsOneWidget);
  });

  testWidgets('SPEC-0001 CA-05: extensão antiga pede atualizar extensão', (
    t,
  ) async {
    await _pump(
      t,
      _FakeQuery(
        const BridgeStatus(versionIssue: BridgeVersionIssue.extensionOutdated),
      ),
    );
    expect(find.text('Atualize a extensão Flask Bridge'), findsOneWidget);
  });

  testWidgets('SPEC-0001 CA-05: Flask antigo pede atualizar o Flask', (
    t,
  ) async {
    await _pump(
      t,
      _FakeQuery(
        const BridgeStatus(versionIssue: BridgeVersionIssue.flaskOutdated),
      ),
    );
    expect(find.text('Atualize o Flask'), findsOneWidget);
  });
}
