import 'package:flutter/material.dart';

import '../application/read_models/session_view.dart';

const _emptyText =
    'Nenhum app em execução. Rode seu app Flutter pelo VS Code (F5).';

String _statusLabel(SessionStatus s) => switch (s) {
  SessionStatus.connecting => 'Conectando',
  SessionStatus.connected => 'Conectada',
  SessionStatus.failed => 'Falhou',
  SessionStatus.disconnected => 'Encerrada',
};

Color _statusColor(SessionStatus s) => switch (s) {
  SessionStatus.connecting => Colors.amber,
  SessionStatus.connected => Colors.green,
  SessionStatus.failed => Colors.redAccent,
  SessionStatus.disconnected => Colors.grey,
};

/// Debug session list plus details of the active one (SPEC-0002 section 8).
class SessionsSidebar extends StatelessWidget {
  const SessionsSidebar({
    super.key,
    required this.query,
    required this.commands,
  });

  final SessionsQuery query;
  final SessionCommands commands;

  @override
  Widget build(BuildContext context) => StreamBuilder<SessionsSnapshot>(
    stream: query.changes,
    initialData: query.current,
    builder: (context, snapshot) {
      final snap = snapshot.data ?? query.current;
      if (snap.sessions.isEmpty) {
        return const Center(
          child: Padding(padding: EdgeInsets.all(16), child: Text(_emptyText)),
        );
      }
      SessionView? active;
      for (final s in snap.sessions) {
        if (s.id == snap.activeId) active = s;
      }
      return Column(
        children: [
          Expanded(
            child: ListView(
              children: [
                for (final s in snap.sessions)
                  _SessionTile(
                    session: s,
                    active: s.id == snap.activeId,
                    commands: commands,
                  ),
              ],
            ),
          ),
          if (active != null) SessionDetails(session: active),
        ],
      );
    },
  );
}

class _SessionTile extends StatelessWidget {
  const _SessionTile({
    required this.session,
    required this.active,
    required this.commands,
  });

  final SessionView session;
  final bool active;
  final SessionCommands commands;

  @override
  Widget build(BuildContext context) {
    final details = [
      if (session.workspaceFolder != null) session.workspaceFolder!,
      if (session.buildMode != null) session.buildMode!.name,
    ].join(' · ');
    return ListTile(
      key: ValueKey('session-${session.id.value}'),
      selected: active,
      selectedTileColor: Colors.white12,
      onTap: () => commands.select(session.id),
      title: Row(
        children: [
          Flexible(child: Text(session.name, overflow: TextOverflow.ellipsis)),
          const SizedBox(width: 8),
          _StatusPill(session.status),
        ],
      ),
      subtitle: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          if (details.isNotEmpty) Text(details),
          if (session.status == SessionStatus.failed &&
              session.failureReason != null)
            Text(
              session.failureReason!,
              style: const TextStyle(color: Colors.redAccent),
            ),
        ],
      ),
      trailing: session.status == SessionStatus.disconnected
          ? IconButton(
              tooltip: 'Remover',
              icon: const Icon(Icons.close),
              onPressed: () => commands.remove(session.id),
            )
          : null,
    );
  }
}

class _StatusPill extends StatelessWidget {
  const _StatusPill(this.status);
  final SessionStatus status;

  @override
  Widget build(BuildContext context) {
    final color = _statusColor(status);
    return DecoratedBox(
      decoration: BoxDecoration(
        color: color.withValues(alpha: 0.2),
        borderRadius: BorderRadius.circular(10),
      ),
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 2),
        child: Text(
          _statusLabel(status),
          style: TextStyle(color: color, fontSize: 12),
        ),
      ),
    );
  }
}

/// Details of the active session: build mode, protocol and isolates.
class SessionDetails extends StatelessWidget {
  const SessionDetails({super.key, required this.session});

  final SessionView session;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.all(16),
    child: Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      mainAxisSize: MainAxisSize.min,
      children: [
        Text('Modo de build: ${session.buildMode?.name ?? '—'}'),
        Text('Protocolo VM Service: ${session.protocolVersion ?? '—'}'),
        const SizedBox(height: 8),
        const Text('Isolates'),
        for (final i in session.isolates)
          Text(i == session.mainIsolate ? '${i.name} (principal)' : i.name),
      ],
    ),
  );
}
