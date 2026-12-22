import * as vscode from 'vscode';
import { BridgeService } from './application/bridgeService';
import { deviceNameOf } from './domain/sessions';
import { fsDiscovery, watchDiscovery } from './infrastructure/discoveryFile';
import { createStatusBar, vscodeIde, vscodeLaunch } from './infrastructure/vscodeIde';
import { wsTransport } from './infrastructure/wsTransport';

const toSession = (s: vscode.DebugSession) => ({
  sessionId: s.id,
  name: s.name,
  workspaceFolder: s.workspaceFolder?.uri.toString(),
  deviceName: deviceNameOf(s.configuration),
});

export function activate(context: vscode.ExtensionContext): void {
  const out = vscode.window.createOutputChannel('Flask Bridge');
  const status = createStatusBar();
  const service = new BridgeService({
    discovery: fsDiscovery,
    transport: wsTransport,
    timers: { setTimeout: (fn, ms) => setTimeout(fn, ms), clearTimeout: (h) => clearTimeout(h as NodeJS.Timeout) },
    ide: { ...vscodeIde, ...vscodeLaunch },
    ideInfo: {
      name: vscode.env.appName,
      version: vscode.version,
      extensionVersion: String(context.extension.packageJSON.version ?? ''),
      workspaceFolders: () => (vscode.workspace.workspaceFolders ?? []).map((f) => f.uri.toString()),
    },
    status,
    logger: { log: (m) => out.appendLine(m) },
  });

  for (const s of vscode.debug.activeDebugSession ? [vscode.debug.activeDebugSession] : []) {
    if (s.type === 'dart') service.onSessionStarted(toSession(s));
  }

  context.subscriptions.push(
    out,
    status,
    vscode.debug.onDidStartDebugSession((s) => s.type === 'dart' && service.onSessionStarted(toSession(s))),
    vscode.debug.onDidTerminateDebugSession((s) => s.type === 'dart' && service.onSessionEnded(s.id)),
    vscode.debug.registerDebugAdapterTrackerFactory('dart', {
      createDebugAdapterTracker(session) {
        service.onSessionStarted(toSession(session)); // the tracker can precede onDidStartDebugSession
        // Observe only: never write to or block DAP traffic.
        return { onDidSendMessage: (m) => service.onDapMessage(session.id, m) };
      },
    }),
    vscode.commands.registerCommand('flaskBridge.reconnect', () => service.reconnectNow()),
    watchDiscovery(() => service.onDiscoveryChanged()),
    { dispose: () => service.dispose() },
  );
  service.start();
}

export function deactivate(): void {}
