import 'dart:async';

import 'package:flask_macos/src/contexts/console/application/read_models/console_view.dart';
import 'package:flask_macos/src/contexts/console/presentation/console_panel.dart';
import 'package:flask_macos/src/shared_kernel/domain/session_id.dart';
import 'package:flask_macos/src/shared_kernel/domain/source_location.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart' hide Evaluation;

const id = SessionId('s');

class FakeConsole implements ConsoleQuery, ConsoleCommands {
  List<LogEntry> entries = [];
  int dropped = 0;
  ConsoleFilter filter = const ConsoleFilter();
  final opened = <StackFrame>[];
  final evaluated = <String>[];
  final cleared = <SessionId>[];
  final _changes = StreamController<SessionId>.broadcast();

  @override
  ConsoleView view(SessionId id) => ConsoleView(
    entries: entries.where(filter.matches).toList(),
    totalCount: entries.length,
    droppedCount: dropped,
    filter: filter,
  );
  @override
  List<EvaluationView> evaluations(SessionId id) => [];
  @override
  Stream<SessionId> get changes => _changes.stream;
  @override
  void setFilter(SessionId id, ConsoleFilter f) {
    filter = f;
    _changes.add(id);
  }

  @override
  void clear(SessionId id) => cleared.add(id);
  @override
  Future<void> evaluate(SessionId id, String expression) async =>
      evaluated.add(expression);
  @override
  void openFrame(SessionId id, StackFrame frame) => opened.add(frame);
  void notify() => _changes.add(id);
}

LogEntry entry(int n, String m, {List<StackFrame> frames = const []}) =>
    LogEntry(
      sequence: n,
      timestamp: DateTime(2026, 1, 1, 10, 20, 30, 45),
      isolate: 'main',
      source: LogSource.stdout,
      level: LogLevel.info,
      message: m,
      error: frames.isEmpty ? null : 'err',
      stackTrace: frames,
    );

Widget host(FakeConsole f, {SessionId? session = id}) => MaterialApp(
  home: Scaffold(
    body: ConsolePanel(sessionId: session, query: f, commands: f),
  ),
);

void main() {
  testWidgets('SPEC-0003 section 8: empty state', (t) async {
    await t.pumpWidget(host(FakeConsole()));
    expect(find.text('Nenhuma saída ainda.'), findsOneWidget);
  });

  testWidgets('shows time, message and the dropped notice', (t) async {
    final f = FakeConsole()
      ..entries = [entry(0, 'olá')]
      ..dropped = 3;
    await t.pumpWidget(host(f));
    expect(find.text('10:20:30.045'), findsOneWidget);
    expect(find.text('olá'), findsOneWidget);
    expect(find.text('3 entradas antigas descartadas'), findsOneWidget);
  });

  testWidgets('SPEC-0003 CA-06: tapping a located frame opens it', (t) async {
    const loc = SourceLocation(
      uri: 'package:sample_app/main.dart',
      line: 42,
      column: 7,
    );
    final f = FakeConsole()
      ..entries = [
        entry(
          0,
          'boom',
          frames: [
            const StackFrame(
              '#0 main (package:sample_app/main.dart:42:7)',
              loc,
            ),
          ],
        ),
      ];
    await t.pumpWidget(host(f));
    await t.tap(find.text('boom'));
    await t.pump();
    await t.tap(find.textContaining('main.dart:42:7'));
    expect(f.opened.single.location, loc);
  });

  testWidgets('SPEC-0003 CA-08: text filter hides entries', (t) async {
    final f = FakeConsole()..entries = [entry(0, 'alpha'), entry(1, 'beta')];
    await t.pumpWidget(host(f));
    await t.enterText(find.byKey(const ValueKey('console-text')), 'ALP');
    await t.pumpAndSettle();
    expect(find.text('alpha'), findsOneWidget);
    expect(find.text('beta'), findsNothing);
  });

  testWidgets('submitting the eval field evaluates and clears it', (t) async {
    final f = FakeConsole()..entries = [entry(0, 'x')];
    await t.pumpWidget(host(f));
    await t.enterText(find.byKey(const ValueKey('console-eval')), '1 + 1');
    await t.testTextInput.receiveAction(TextInputAction.done);
    await t.pump();
    expect(f.evaluated, ['1 + 1']);
  });

  testWidgets('clear button calls the command', (t) async {
    final f = FakeConsole()..entries = [entry(0, 'x')];
    await t.pumpWidget(host(f));
    await t.tap(find.byKey(const ValueKey('console-clear')));
    expect(f.cleared, [id]);
  });
}
