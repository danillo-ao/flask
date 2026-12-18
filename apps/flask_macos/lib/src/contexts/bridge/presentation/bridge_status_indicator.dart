import 'package:flutter/material.dart';

import '../application/read_models/bridge_status.dart';

/// Permanent IDE link indicator (SPEC-0001 section 8).
class BridgeStatusIndicator extends StatelessWidget {
  const BridgeStatusIndicator({
    super.key,
    required this.query,
    this.onInstallHelp = _noop,
  });

  final BridgeStatusQuery query;
  final VoidCallback onInstallHelp;

  static void _noop() {}

  @override
  Widget build(BuildContext context) => StreamBuilder<BridgeStatus>(
    stream: query.changes,
    initialData: query.current,
    builder: (context, snapshot) {
      final status = snapshot.data ?? query.current;
      final issue = switch (status.versionIssue) {
        BridgeVersionIssue.extensionOutdated =>
          'Atualize a extensão Flask Bridge',
        BridgeVersionIssue.flaskOutdated => 'Atualize o Flask',
        BridgeVersionIssue.none => null,
      };
      final children = <Widget>[
        if (status.connected)
          Tooltip(
            message: status.links
                .map((l) => l.workspaceFolders.join(', '))
                .join('\n'),
            child: const Text('VS Code conectado'),
          )
        else ...[
          const Text('VS Code não conectado'),
          const SizedBox(width: 8),
          InkWell(
            onTap: onInstallHelp,
            child: const Text(
              'Instalar a extensão Flask Bridge',
              style: TextStyle(decoration: TextDecoration.underline),
            ),
          ),
        ],
        if (issue != null) ...[const SizedBox(width: 8), Text(issue)],
      ];
      return Wrap(
        crossAxisAlignment: WrapCrossAlignment.center,
        children: children,
      );
    },
  );
}
