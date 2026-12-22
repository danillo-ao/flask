import * as vscode from 'vscode';
import type { IdePort, LaunchConfiguration, StatusSink } from '../application/ports';

export const vscodeIde: Omit<IdePort, 'launchConfigurations' | 'startDebugging'> = {
  async readText(fileUri) {
    try {
      const bytes = await vscode.workspace.fs.readFile(vscode.Uri.parse(fileUri));
      return Buffer.from(bytes).toString('utf8');
    } catch {
      return undefined;
    }
  },
  async open(fileUri, line, column) {
    const uri = vscode.Uri.parse(fileUri);
    try {
      await vscode.workspace.fs.stat(uri);
    } catch {
      return false;
    }
    const pos = new vscode.Position(Math.max(0, line - 1), Math.max(0, (column ?? 1) - 1));
    await vscode.window.showTextDocument(uri, { selection: new vscode.Range(pos, pos) });
    vscode.window.activeTextEditor?.revealRange(new vscode.Range(pos, pos), vscode.TextEditorRevealType.InCenter);
    return true;
  },
};

export const vscodeLaunch: Pick<IdePort, 'launchConfigurations' | 'startDebugging'> = {
  async launchConfigurations(folderUri) {
    const configs = vscode.workspace.getConfiguration('launch', vscode.Uri.parse(folderUri)).get<unknown[]>('configurations');
    return Array.isArray(configs) ? configs.filter((c): c is LaunchConfiguration => !!c && typeof c === 'object') : [];
  },
  async startDebugging(folderUri, config) {
    const folder = vscode.workspace.getWorkspaceFolder(vscode.Uri.parse(folderUri));
    if (!folder) return false;
    return vscode.debug.startDebugging(folder, config as string | vscode.DebugConfiguration);
  },
};

export function createStatusBar(): StatusSink & vscode.Disposable {
  const item = vscode.window.createStatusBarItem(vscode.StatusBarAlignment.Right, 0);
  item.command = 'flaskBridge.reconnect';
  item.show();
  return {
    setConnected(c) {
      item.text = c ? 'Flask: conectado' : 'Flask: desconectado';
    },
    dispose: () => item.dispose(),
  };
}
