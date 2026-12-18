import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart' show ScrollDirection;
import 'package:flutter/services.dart';
import 'package:flutter/scheduler.dart';

import '../../../shared_kernel/domain/session_id.dart';
import '../application/read_models/console_view.dart';

const _emptyText = 'Nenhuma saída ainda.';
const _noMatchText = 'Nenhuma entrada corresponde aos filtros.';

String _two(int n) => n.toString().padLeft(2, '0');
String formatTime(DateTime t) =>
    '${_two(t.hour)}:${_two(t.minute)}:${_two(t.second)}.'
    '${t.millisecond.toString().padLeft(3, '0')}';

String _sourceLabel(LogSource s) => switch (s) {
  LogSource.stdout => 'stdout',
  LogSource.stderr => 'stderr',
  LogSource.logging => 'log',
  LogSource.flutterError => 'flutter',
};

Color _levelColor(LogLevel l) => switch (l) {
  _ when l.value >= LogLevel.severe.value => Colors.redAccent,
  LogLevel.warning => Colors.amber,
  LogLevel.info => Colors.lightBlueAccent,
  _ => Colors.grey,
};

/// Console of the active session (SPEC-0003 section 8).
class ConsolePanel extends StatefulWidget {
  const ConsolePanel({
    super.key,
    required this.sessionId,
    required this.query,
    required this.commands,
  });

  final SessionId? sessionId;
  final ConsoleQuery query;
  final ConsoleCommands commands;

  @override
  State<ConsolePanel> createState() => _ConsolePanelState();
}

class _ConsolePanelState extends State<ConsolePanel> {
  final _scroll = ScrollController();
  final _filterText = TextEditingController();
  final _evalText = TextEditingController();
  final _expanded = <int>{};
  StreamSubscription<SessionId>? _sub;
  bool _follow = true;
  bool _frameScheduled = false;
  int _historyIndex = -1; // -1: not browsing

  @override
  void initState() {
    super.initState();
    _subscribe();
  }

  @override
  void didUpdateWidget(ConsolePanel old) {
    super.didUpdateWidget(old);
    if (old.sessionId != widget.sessionId || old.query != widget.query) {
      _expanded.clear();
      _historyIndex = -1;
      unawaited(_sub?.cancel());
      _subscribe();
    }
  }

  // Many entries per frame cost one rebuild (SPEC-0003 section 9).
  void _subscribe() {
    _sub = widget.query.changes.where((id) => id == widget.sessionId).listen((
      _,
    ) {
      if (_frameScheduled) return;
      _frameScheduled = true;
      SchedulerBinding.instance
        ..scheduleFrameCallback((_) {
          _frameScheduled = false;
          if (mounted) setState(() {});
        })
        ..scheduleFrame();
    });
  }

  @override
  void dispose() {
    unawaited(_sub?.cancel());
    _scroll.dispose();
    _filterText.dispose();
    _evalText.dispose();
    super.dispose();
  }

  void _stickToEnd() {
    if (!_follow) return;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (_scroll.hasClients) {
        _scroll.jumpTo(_scroll.position.maxScrollExtent);
      }
    });
  }

  void _setFilter(ConsoleFilter f) {
    widget.commands.setFilter(widget.sessionId!, f);
  }

  void _submit(SessionId id) {
    final text = _evalText.text;
    if (text.trim().isEmpty) return;
    _evalText.clear();
    _historyIndex = -1;
    unawaited(widget.commands.evaluate(id, text));
  }

  KeyEventResult _browseHistory(SessionId id, KeyEvent e) {
    if (e is! KeyDownEvent) return KeyEventResult.ignored;
    final history = widget.query
        .evaluations(id)
        .map((x) => x.expression)
        .toList();
    if (history.isEmpty) return KeyEventResult.ignored;
    if (e.logicalKey == LogicalKeyboardKey.arrowUp) {
      _historyIndex = (_historyIndex + 1).clamp(0, history.length - 1);
    } else if (e.logicalKey == LogicalKeyboardKey.arrowDown) {
      _historyIndex = (_historyIndex - 1).clamp(-1, history.length - 1);
    } else {
      return KeyEventResult.ignored;
    }
    final text = _historyIndex < 0
        ? ''
        : history[history.length - 1 - _historyIndex];
    _evalText.value = TextEditingValue(
      text: text,
      selection: TextSelection.collapsed(offset: text.length),
    );
    return KeyEventResult.handled;
  }

  @override
  Widget build(BuildContext context) {
    final id = widget.sessionId;
    if (id == null) return const Center(child: Text(_emptyText));
    final view = widget.query.view(id);
    _stickToEnd();
    return Column(
      children: [
        _filters(id, view),
        if (view.droppedCount > 0)
          Padding(
            padding: const EdgeInsets.all(4),
            child: Text(
              '${view.droppedCount} entradas antigas descartadas',
              key: const ValueKey('console-dropped'),
            ),
          ),
        Expanded(child: _list(id, view)),
        _evaluation(id),
      ],
    );
  }

  Widget _filters(SessionId id, ConsoleView view) => Padding(
    padding: const EdgeInsets.all(8),
    child: Wrap(
      spacing: 8,
      runSpacing: 4,
      crossAxisAlignment: WrapCrossAlignment.center,
      children: [
        DropdownButton<LogLevel>(
          key: const ValueKey('console-level'),
          value: view.filter.minLevel,
          items: [
            for (final l in LogLevel.values)
              DropdownMenuItem(value: l, child: Text(l.name)),
          ],
          onChanged: (l) =>
              l == null ? null : _setFilter(view.filter.copyWith(minLevel: l)),
        ),
        for (final s in LogSource.values)
          FilterChip(
            key: ValueKey('console-source-${s.name}'),
            label: Text(_sourceLabel(s)),
            selected: view.filter.sources.contains(s),
            onSelected: (on) => _setFilter(
              view.filter.copyWith(
                sources: {
                  for (final x in LogSource.values)
                    if (x == s ? on : view.filter.sources.contains(x)) x,
                },
              ),
            ),
          ),
        SizedBox(
          width: 220,
          child: TextField(
            key: const ValueKey('console-text'),
            controller: _filterText,
            decoration: const InputDecoration(
              isDense: true,
              hintText: 'Filtrar texto',
            ),
            onChanged: (t) => _setFilter(view.filter.copyWith(text: t)),
          ),
        ),
        TextButton(
          key: const ValueKey('console-clear'),
          onPressed: () => widget.commands.clear(id),
          child: const Text('Limpar'),
        ),
      ],
    ),
  );

  Widget _list(SessionId id, ConsoleView view) {
    if (view.entries.isEmpty) {
      return Center(
        child: Text(view.totalCount == 0 ? _emptyText : _noMatchText),
      );
    }
    return NotificationListener<UserScrollNotification>(
      onNotification: (n) {
        if (n.direction == ScrollDirection.forward) _follow = false;
        if (n.metrics.extentAfter < 4) _follow = true;
        return false;
      },
      child: ListView.builder(
        controller: _scroll,
        itemCount: view.entries.length,
        itemBuilder: (context, i) => _EntryRow(
          entry: view.entries[i],
          expanded: _expanded.contains(view.entries[i].sequence),
          onToggle: () => setState(() {
            final s = view.entries[i].sequence;
            if (!_expanded.remove(s)) _expanded.add(s);
          }),
          onFrame: (f) => widget.commands.openFrame(id, f),
        ),
      ),
    );
  }

  Widget _evaluation(SessionId id) {
    final evals = widget.query.evaluations(id);
    final last = evals.isEmpty ? null : evals.last;
    return Padding(
      padding: const EdgeInsets.all(8),
      child: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          if (last != null)
            SelectableText(switch (last.state) {
              EvaluationState.running => '… ${last.expression}',
              EvaluationState.succeeded =>
                '${last.expression} → ${last.resultText}',
              EvaluationState.failed =>
                '${last.expression} ✗ ${last.errorText}',
            }, key: const ValueKey('console-eval-result')),
          Focus(
            onKeyEvent: (_, e) => _browseHistory(id, e),
            child: TextField(
              key: const ValueKey('console-eval'),
              controller: _evalText,
              decoration: const InputDecoration(
                isDense: true,
                prefixText: '> ',
                hintText: 'Avaliar expressão Dart',
              ),
              onSubmitted: (_) => _submit(id),
            ),
          ),
        ],
      ),
    );
  }
}

class _EntryRow extends StatelessWidget {
  const _EntryRow({
    required this.entry,
    required this.expanded,
    required this.onToggle,
    required this.onFrame,
  });
  final LogEntry entry;
  final bool expanded;
  final VoidCallback onToggle;
  final void Function(StackFrame) onFrame;

  @override
  Widget build(BuildContext context) {
    final e = entry;
    return Column(
      key: ValueKey('console-entry-${e.sequence}'),
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        InkWell(
          onTap: e.expandable ? onToggle : null,
          child: Row(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Container(width: 3, height: 18, color: _levelColor(e.level)),
              const SizedBox(width: 6),
              Text(
                formatTime(e.timestamp),
                style: const TextStyle(fontFamily: 'monospace'),
              ),
              const SizedBox(width: 8),
              SizedBox(width: 56, child: Text(_sourceLabel(e.source))),
              if (e.loggerName != null) Text('[${e.loggerName}] '),
              Expanded(child: Text(e.message)),
              if (e.expandable)
                Icon(expanded ? Icons.expand_less : Icons.expand_more),
            ],
          ),
        ),
        if (expanded) ...[
          if (e.error != null)
            Padding(
              padding: const EdgeInsets.only(left: 80),
              child: SelectableText(e.error!),
            ),
          for (final f in e.stackTrace)
            Padding(
              padding: const EdgeInsets.only(left: 80),
              child: f.location == null
                  ? Text(f.text)
                  : InkWell(
                      onTap: () => onFrame(f),
                      child: Text(
                        f.text,
                        style: const TextStyle(
                          decoration: TextDecoration.underline,
                          color: Colors.lightBlueAccent,
                        ),
                      ),
                    ),
            ),
        ],
      ],
    );
  }
}
