import 'dart:async';

import 'package:flask_macos/src/contexts/session/application/read_models/session_view.dart';
import 'package:flask_macos/src/contexts/session/domain/model/build_mode.dart';
import 'package:flask_macos/src/contexts/session/presentation/sessions_sidebar.dart';
import 'package:flask_macos/src/shared_kernel/domain/isolate_ref.dart';
import 'package:flask_macos/src/shared_kernel/domain/session_id.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

class _Fake implements SessionsQuery, SessionCommands {
  _Fake(this.current);
  final _ctrl = StreamController<SessionsSnapshot>.broadcast();
  @override
  SessionsSnapshot current;
  @override
  Stream<SessionsSnapshot> get changes => _ctrl.stream;
  void emit(SessionsSnapshot s) => _ctrl.add(current = s);
  final selected = <SessionId>[];
  final removed = <SessionId>[];
  @override
  void select(SessionId id) => selected.add(id);
  @override
  void remove(SessionId id) => removed.add(id);
}

Future<void> _pump(WidgetTester t, _Fake f) => t.pumpWidget(
  MaterialApp(
    theme: ThemeData.dark(),
    home: Scaffold(
      body: SessionsSidebar(query: f, commands: f),
    ),
  ),
);

const _main = IsolateRef(id: 'i1', name: 'main');
const _aux = IsolateRef(id: 'i2', name: 'worker');
const _a = SessionId('a');
const _b = SessionId('b');

SessionView _s(SessionId id, SessionStatus st, {String? reason}) => SessionView(
  id: id,
  name: 'app-${id.value}',
  status: st,
  workspaceFolder: '/proj/${id.value}',
  buildMode: BuildMode.debug,
  protocolVersion: '4.16',
  failureReason: reason,
  isolates: const [_main, _aux],
  mainIsolate: _main,
);

void main() {
  testWidgets('SPEC-0002 UI: estado vazio', (t) async {
    await _pump(t, _Fake(const SessionsSnapshot()));
    expect(
      find.text(
        'Nenhum app em execução. Rode seu app Flutter pelo VS Code (F5).',
      ),
      findsOneWidget,
    );
  });

  testWidgets('SPEC-0002 UI: status pills e toque seleciona', (t) async {
    final f = _Fake(
      SessionsSnapshot(
        sessions: [
          _s(_a, SessionStatus.connecting),
          _s(_b, SessionStatus.connected),
        ],
        activeId: _b,
      ),
    );
    await _pump(t, f);
    expect(find.text('Conectando'), findsOneWidget);
    expect(find.text('Conectada'), findsOneWidget);
    await t.tap(find.text('app-a'));
    expect(f.selected, [_a]);
  });

  testWidgets('SPEC-0002 UI: falha mostra motivo e sem tentar de novo', (
    t,
  ) async {
    await _pump(
      t,
      _Fake(
        SessionsSnapshot(
          sessions: [_s(_a, SessionStatus.failed, reason: 'host não local')],
        ),
      ),
    );
    expect(find.text('Falhou'), findsOneWidget);
    expect(find.text('host não local'), findsOneWidget);
    expect(find.byType(IconButton), findsNothing);
    expect(find.textContaining('novo'), findsNothing);
  });

  testWidgets('SPEC-0002 UI: remover só em sessão encerrada', (t) async {
    final f = _Fake(
      SessionsSnapshot(
        sessions: [
          _s(_a, SessionStatus.connected),
          _s(_b, SessionStatus.disconnected),
        ],
      ),
    );
    await _pump(t, f);
    expect(find.byType(IconButton), findsOneWidget);
    await t.tap(find.byType(IconButton));
    expect(f.removed, [_b]);
  });

  testWidgets('SPEC-0002 UI: detalhes da ativa com isolate principal', (
    t,
  ) async {
    final f = _Fake(
      SessionsSnapshot(
        sessions: [_s(_a, SessionStatus.connected)],
        activeId: _a,
      ),
    );
    await _pump(t, f);
    expect(find.text('Modo de build: debug'), findsOneWidget);
    expect(find.text('Protocolo VM Service: 4.16'), findsOneWidget);
    expect(find.text('main (principal)'), findsOneWidget);
    expect(find.text('worker'), findsOneWidget);
  });
}
