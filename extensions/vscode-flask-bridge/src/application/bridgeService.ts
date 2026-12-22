import { SessionRegistry, extractVmServiceUri, type DartSession } from '../domain/sessions';
import { readBridgeInfo, type DiscoveryDeps } from './discovery';
import { RpcError, openLocation, type OpenLocationParams } from './openLocation';
import type { IdeInfo, IdePort, Logger, StatusSink, Timers, Transport, TransportFactory } from './ports';

export const PROTOCOL_VERSION = 1;
const ERR_BAD_TOKEN = -32001;
const ERR_BAD_VERSION = -32002;
const ERR_FOREIGN_FOLDER = -32020;
const DEFAULT_LAUNCH = { type: 'dart', request: 'launch', name: 'Flutter' };
/** Flask closed the link because the user asked ("Desconectar", SPEC-0023). */
const CLOSE_BY_USER = 4000;
const MIN_BACKOFF_MS = 1000;
const MAX_BACKOFF_MS = 30000;
const FILE_CHANGE_DEBOUNCE_MS = 200;

export interface BridgeServiceDeps {
  discovery: DiscoveryDeps;
  transport: TransportFactory;
  timers: Timers;
  ide: IdePort;
  ideInfo: IdeInfo;
  status: StatusSink;
  logger: Logger;
}

type Rpc = { id?: number | string | null; method?: string; params?: any; result?: unknown; error?: { code: number; message: string } };

export class BridgeService {
  readonly sessions = new SessionRegistry();
  private transport?: Transport;
  private connecting = false;
  private connected = false;
  private blocked = false; // -32002 or close 4000: wait for a new bridge.json or manual reconnect
  private retryHandle: unknown;
  private failures = 0;
  private nextId = 1;
  private helloId?: number;

  constructor(private readonly d: BridgeServiceDeps) {}

  start(): void {
    this.d.status.setConnected(false);
    void this.attempt();
  }

  /** Status bar click. */
  reconnectNow(): void {
    if (this.connected || this.connecting) return;
    this.blocked = false;
    this.failures = 0;
    this.schedule(0);
  }

  /** bridge.json created or changed. */
  onDiscoveryChanged(): void {
    if (this.connected || this.connecting) return;
    this.blocked = false;
    this.failures = 0;
    this.schedule(FILE_CHANGE_DEBOUNCE_MS);
  }

  dispose(): void {
    this.d.timers.clearTimeout(this.retryHandle);
    this.blocked = true;
    this.transport?.close();
  }

  // --- session tracking (works with Flask down) ---

  onSessionStarted(s: DartSession): void {
    if (this.sessions.start(s)) {
      this.notify('session.started', { sessionId: s.sessionId, name: s.name, workspaceFolder: s.workspaceFolder, deviceName: s.deviceName });
    }
  }

  onVmServiceUri(sessionId: string, vmServiceUri: string): void {
    if (this.sessions.setVmServiceUri(sessionId, vmServiceUri)) {
      this.notify('session.vmServiceAvailable', { sessionId, vmServiceUri });
    } else if (this.sessions.get(sessionId)?.vmServiceUri !== vmServiceUri) {
      this.d.logger.log(`ignored second vmServiceUri for session ${sessionId}`);
    }
  }

  onSessionEnded(sessionId: string): void {
    if (this.sessions.end(sessionId)) this.notify('session.ended', { sessionId });
  }

  /** Observes one DAP message sent by the adapter. Never alters it. */
  onDapMessage(sessionId: string, message: unknown): void {
    const uri = extractVmServiceUri(message);
    if (uri) this.onVmServiceUri(sessionId, uri);
  }

  // --- connection ---

  private schedule(ms: number): void {
    this.d.timers.clearTimeout(this.retryHandle);
    this.retryHandle = this.d.timers.setTimeout(() => void this.attempt(), ms);
  }

  private scheduleBackoff(): void {
    if (this.blocked) return;
    const ms = Math.min(MIN_BACKOFF_MS * 2 ** this.failures, MAX_BACKOFF_MS);
    this.failures++;
    this.schedule(ms);
  }

  private async attempt(): Promise<void> {
    if (this.connected || this.connecting) return;
    this.connecting = true;
    let info;
    try {
      info = await readBridgeInfo(this.d.discovery);
    } catch (e) {
      this.d.logger.log(`discovery failed: ${String(e)}`);
    }
    if (!info) {
      this.connecting = false;
      this.d.status.setConnected(false);
      this.scheduleBackoff();
      return;
    }
    const { token } = info;
    let transport: Transport;
    try {
      transport = this.d.transport(info.port, {
        onOpen: () => this.sendHello(token),
        onMessage: (t) => this.onText(t),
        onClose: (code) => this.onClosed(code),
      });
    } catch (e) {
      this.d.logger.log(`connect failed: ${String(e)}`);
      this.connecting = false;
      this.scheduleBackoff();
      return;
    }
    this.transport = transport;
  }

  private sendHello(token: string): void {
    this.helloId = this.nextId++;
    this.send({
      jsonrpc: '2.0',
      id: this.helloId,
      method: 'bridge.hello',
      params: {
        token,
        protocolVersion: PROTOCOL_VERSION,
        ide: { name: this.d.ideInfo.name, version: this.d.ideInfo.version },
        workspaceFolders: this.d.ideInfo.workspaceFolders(),
        ...(this.d.ideInfo.extensionVersion ? { extensionVersion: this.d.ideInfo.extensionVersion } : {}),
      },
    });
  }

  private onClosed(code?: number): void {
    if (code === CLOSE_BY_USER) this.blocked = true;
    const wasConnected = this.connected;
    this.connected = false;
    this.connecting = false;
    this.transport = undefined;
    this.helloId = undefined;
    this.d.status.setConnected(false);
    if (wasConnected) this.failures = 0;
    this.scheduleBackoff();
  }

  private onText(text: string): void {
    let m: Rpc;
    try {
      m = JSON.parse(text) as Rpc;
    } catch {
      return; // not JSON-RPC; ignore
    }
    if (!m || typeof m !== 'object' || Array.isArray(m)) return;
    if (m.method) void this.onRequest(m);
    else if (m.id !== undefined && m.id === this.helloId) this.onHelloResponse(m);
  }

  private onHelloResponse(m: Rpc): void {
    this.helloId = undefined;
    if (m.error) {
      // never log params (token): only the code and message from Flask
      this.d.logger.log(`bridge.hello rejected: ${m.error.code} ${m.error.message}`);
      if (m.error.code === ERR_BAD_VERSION) this.blocked = true;
      this.connecting = false;
      this.d.status.setConnected(false);
      this.transport?.close(); // onClosed schedules backoff unless blocked
      return;
    }
    this.connecting = false;
    this.connected = true;
    this.failures = 0;
    this.d.status.setConnected(true);
  }

  private async onRequest(m: Rpc): Promise<void> {
    const isRequest = m.id !== undefined && m.id !== null;
    try {
      let result: unknown;
      if (m.method === 'bridge.ping') {
        result = { sentAt: (m.params as { sentAt?: unknown } | undefined)?.sentAt };
      } else if (m.method === 'ide.startDebugging') {
        result = { started: await this.startDebugging(m.params) };
      } else if (m.method === 'ide.listSessions') {
        result = { sessions: this.sessions.list() };
      } else if (m.method === 'ide.openLocation') {
        const p = m.params as OpenLocationParams | undefined;
        if (!p || typeof p.uri !== 'string' || typeof p.line !== 'number') throw new RpcError(-32602, 'invalid params');
        // Params carry no sessionId: try session folders first, then this window's folders.
        const folders = [
          ...this.sessions.list().map((s) => s.workspaceFolder),
          ...this.d.ideInfo.workspaceFolders(),
        ].filter((f): f is string => !!f);
        await openLocation(p, this.d.ide, [...new Set(folders)]);
        result = {};
      } else {
        throw new RpcError(-32601, `method not found: ${m.method}`);
      }
      if (isRequest) this.send({ jsonrpc: '2.0', id: m.id, result });
    } catch (e) {
      if (!isRequest) return;
      const err = e instanceof RpcError ? e : new RpcError(-32603, String(e));
      this.send({ jsonrpc: '2.0', id: m.id, error: { code: err.code, message: err.message } });
    }
  }

  /** As F5 (SPEC-0024): the first dart/launch configuration of the folder, else the default one. */
  private async startDebugging(params: unknown): Promise<boolean> {
    const folder = (params as { workspaceFolder?: unknown } | undefined)?.workspaceFolder;
    if (typeof folder !== 'string') throw new RpcError(-32602, 'invalid params');
    if (!this.d.ideInfo.workspaceFolders().includes(folder)) throw new RpcError(ERR_FOREIGN_FOLDER, 'folder not in this window');
    const configs = await this.d.ide.launchConfigurations(folder);
    const found = configs.find((c) => c.type === 'dart' && c.request === 'launch' && typeof c.name === 'string');
    return this.d.ide.startDebugging(folder, found ? found.name! : DEFAULT_LAUNCH);
  }

  private notify(method: string, params: object): void {
    if (this.connected) this.send({ jsonrpc: '2.0', method, params });
  }

  private send(o: object): void {
    this.transport?.send(JSON.stringify(o));
  }
}
