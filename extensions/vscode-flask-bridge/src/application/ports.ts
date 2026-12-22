export interface BridgeInfo {
  protocolVersion: number;
  port: number;
  token: string;
  pid: number;
}

export interface TransportHandlers {
  onOpen(): void;
  onMessage(text: string): void;
  /** WebSocket close code, when the server sent one. */
  onClose(code?: number): void;
}
export interface Transport {
  send(text: string): void;
  close(): void;
}
export type TransportFactory = (port: number, handlers: TransportHandlers) => Transport;

export interface Timers {
  setTimeout(fn: () => void, ms: number): unknown;
  clearTimeout(handle: unknown): void;
}

export interface IdeInfo {
  name: string;
  version: string;
  /** This extension's version, sent in bridge.hello (SPEC-0023). */
  extensionVersion?: string;
  workspaceFolders: () => string[];
}

/** Everything the application needs from the IDE; implemented with the vscode API. */
export interface IdePort {
  /** Reads a file URI as text; undefined when missing. */
  readText(fileUri: string): Promise<string | undefined>;
  /** Opens the file in this window at 1-based line/column; false when it does not exist. */
  open(fileUri: string, line: number, column?: number): Promise<boolean>;
  /** `configurations` of the folder's launch.json; empty when there is none. */
  launchConfigurations(folderUri: string): Promise<LaunchConfiguration[]>;
  /** vscode.debug.startDebugging on that folder, by configuration name or object. */
  startDebugging(folderUri: string, config: string | LaunchConfiguration): Promise<boolean>;
}

export interface LaunchConfiguration {
  type?: string;
  request?: string;
  name?: string;
  [key: string]: unknown;
}

export interface StatusSink {
  setConnected(connected: boolean): void;
}
export interface Logger {
  log(message: string): void;
}
