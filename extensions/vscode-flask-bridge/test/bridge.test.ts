import { describe, expect, test } from 'vitest';
import { WebSocketServer } from 'ws';
import type { AddressInfo } from 'node:net';
import { BridgeService } from '../src/application/bridgeService';
import type { IdePort, TransportHandlers, TransportFactory } from '../src/application/ports';
import { wsTransport } from '../src/infrastructure/wsTransport';
import { deviceNameOf } from '../src/domain/sessions';

class FakeTimers {
  now = 0;
  private seq = 0;
  private items = new Map<number, { at: number; fn: () => void }>();
  setTimeout(fn: () => void, ms: number) {
    const id = ++this.seq;
    this.items.set(id, { at: this.now + ms, fn });
    return id;
  }
  clearTimeout(h: unknown) {
    this.items.delete(h as number);
  }
  async advance(ms: number) {
    const end = this.now + ms;
    for (;;) {
      const next = [...this.items.entries()].filter(([, v]) => v.at <= end).sort((a, b) => a[1].at - b[1].at)[0];
      if (!next) break;
      this.items.delete(next[0]);
      this.now = next[1].at;
      next[1].fn();
      await flush();
    }
    this.now = end;
  }
}
const flush = () => new Promise<void>((r) => setImmediate(r));

class FakeTransport {
  sent: any[] = [];
  closed = false;
  constructor(readonly port: number, readonly h: TransportHandlers) {}
  send(t: string) { this.sent.push(JSON.parse(t)); }
  close() { this.closed = true; this.h.onClose(); }
  receive(o: object) { this.h.onMessage(JSON.stringify(o)); }
}

function setup(opts: { file?: () => string | undefined; alive?: boolean; files?: Record<string, string>; existing?: Set<string>; launch?: Record<string, object[]> } = {}) {
  const timers = new FakeTimers();
  const transports: FakeTransport[] = [];
  const statuses: boolean[] = [];
  const logs: string[] = [];
  const opened: any[] = [];
  const started: any[] = [];
  const state = { file: opts.file ?? (() => JSON.stringify({ protocolVersion: 1, port: 5000, token: 'SECRET', pid: 1 })), alive: opts.alive ?? true };
  const ide: IdePort = {
    readText: async (u) => opts.files?.[u],
    open: async (u, l, c) => {
      if (opts.existing && !opts.existing.has(u)) return false;
      opened.push([u, l, c]);
      return true;
    },
    launchConfigurations: async (f) => (opts.launch?.[f] ?? []) as any,
    startDebugging: async (f, c) => (started.push([f, c]), true),
  };
  const transport: TransportFactory = (port, h) => {
    const t = new FakeTransport(port, h);
    transports.push(t);
    return t;
  };
  const svc = new BridgeService({
    discovery: { readFile: async () => state.file(), isPidAlive: () => state.alive },
    transport,
    timers,
    ide,
    ideInfo: { name: 'Visual Studio Code', version: '1.90.0', extensionVersion: '0.2.0', workspaceFolders: () => ['file:///ws'] },
    status: { setConnected: (c) => statuses.push(c) },
    logger: { log: (m) => logs.push(m) },
  });
  const connect = async () => {
    svc.start();
    await flush();
    const t = transports.at(-1)!;
    t.h.onOpen();
    t.receive({ jsonrpc: '2.0', id: t.sent[0].id, result: { flaskVersion: '1' } });
    return t;
  };
  return { svc, timers, transports, statuses, logs, opened, started, state, connect };
}

describe('bridge', () => {
  test('SPEC-0001 CA-09: responde ide.listSessions com sessoes ja em andamento', async () => {
    const s = setup();
    s.svc.onSessionStarted({ sessionId: 'a', name: 'app', workspaceFolder: 'file:///ws' });
    s.svc.onVmServiceUri('a', 'ws://127.0.0.1:1/x=/ws');
    const t = await s.connect();
    expect(t.sent[0].method).toBe('bridge.hello');
    expect(t.sent[0].params).toMatchObject({ protocolVersion: 1, ide: { name: 'Visual Studio Code' }, workspaceFolders: ['file:///ws'] });
    t.receive({ jsonrpc: '2.0', id: 7, method: 'ide.listSessions' });
    await flush();
    expect(t.sent[1]).toEqual({
      jsonrpc: '2.0', id: 7,
      result: { sessions: [{ sessionId: 'a', name: 'app', workspaceFolder: 'file:///ws', vmServiceUri: 'ws://127.0.0.1:1/x=/ws' }] },
    });
    expect(s.statuses.at(-1)).toBe(true);
  });

  test('SPEC-0001 CA-11: evento DAP dart.debuggerUris vira session.vmServiceAvailable', async () => {
    const s = setup();
    const t = await s.connect();
    s.svc.onSessionStarted({ sessionId: 'a', name: 'app' });
    s.svc.onDapMessage('a', { type: 'event', event: 'output', body: {} });
    s.svc.onDapMessage('a', { type: 'event', event: 'dart.debuggerUris', body: { vmServiceUri: 'ws://127.0.0.1:5/abc=/ws' } });
    s.svc.onDapMessage('a', { type: 'event', event: 'dart.debuggerUris', body: { vmServiceUri: 'ws://127.0.0.1:6/other=/ws' } });
    expect(t.sent.slice(1).map((m) => [m.method, m.params])).toEqual([
      ['session.started', { sessionId: 'a', name: 'app' }],
      ['session.vmServiceAvailable', { sessionId: 'a', vmServiceUri: 'ws://127.0.0.1:5/abc=/ws' }],
    ]);
    s.svc.onSessionEnded('a');
    expect(t.sent.at(-1).method).toBe('session.ended');
  });

  test('SPEC-0001 CA-12: pid inexistente nao tenta conectar e mostra desconectado', async () => {
    const s = setup({ alive: false });
    s.svc.start();
    await flush();
    expect(s.transports).toHaveLength(0);
    expect(s.statuses.at(-1)).toBe(false);
  });

  test('SPEC-0001 CA-12: JSON incompleto e invalido', async () => {
    const s = setup({ file: () => JSON.stringify({ port: 1, token: 't', pid: 1 }) });
    s.svc.start();
    await flush();
    expect(s.transports).toHaveLength(0);
  });

  test('SPEC-0001 CA-13: reconecta em ate 2 s apos novo bridge.json', async () => {
    const s = setup({ alive: false });
    s.svc.start();
    await flush();
    await s.timers.advance(5000); // backoff grows: 1s, 2s
    s.state.alive = true;
    s.svc.onDiscoveryChanged();
    await s.timers.advance(1999);
    expect(s.transports).toHaveLength(1);
  });

  test('SPEC-0001 CA-13: backoff exponencial de 1 s ate 30 s', async () => {
    const s = setup({ alive: false });
    let reads = 0;
    s.state.file = () => (reads++, JSON.stringify({ protocolVersion: 1, port: 1, token: 't', pid: 1 }));
    s.svc.start();
    await flush();
    const at: number[] = [];
    for (let i = 0; i < 9; i++) {
      const before = reads;
      while (reads === before) await s.timers.advance(500);
      at.push(s.timers.now);
    }
    const gaps = at.slice(1).map((v, i) => v - at[i]!);
    expect(gaps.slice(0, 5)).toEqual([2000, 4000, 8000, 16000, 30000]);
    expect(Math.max(...gaps)).toBe(30000);
  });

  test('SPEC-0001 CA-03: erro -32001 mostra desconectado, loga sem token', async () => {
    const s = setup();
    s.svc.start();
    await flush();
    const t = s.transports[0]!;
    t.h.onOpen();
    t.receive({ jsonrpc: '2.0', id: t.sent[0].id, error: { code: -32001, message: 'invalid token' } });
    expect(t.closed).toBe(true);
    expect(s.statuses.at(-1)).toBe(false);
    expect(s.logs.join('\n')).not.toContain('SECRET');
    await s.timers.advance(1000); // retried with backoff
    expect(s.transports).toHaveLength(2);
  });

  test('SPEC-0001 CA-05: erro -32002 nao entra em retry; novo bridge.json retoma', async () => {
    const s = setup();
    s.svc.start();
    await flush();
    const t = s.transports[0]!;
    t.h.onOpen();
    t.receive({ jsonrpc: '2.0', id: t.sent[0].id, error: { code: -32002, message: 'version' } });
    expect(s.statuses.at(-1)).toBe(false);
    await s.timers.advance(120000);
    expect(s.transports).toHaveLength(1);
    s.svc.onDiscoveryChanged();
    await s.timers.advance(300);
    expect(s.transports).toHaveLength(2);
  });

  test('SPEC-0023 CA-01: hello leva extensionVersion e bridge.ping ecoa sentAt', async () => {
    const s = setup();
    const t = await s.connect();
    expect(t.sent[0].params.extensionVersion).toBe('0.2.0');
    t.receive({ jsonrpc: '2.0', id: 5, method: 'bridge.ping', params: { sentAt: 123456 } });
    await flush();
    expect(t.sent.at(-1)).toEqual({ jsonrpc: '2.0', id: 5, result: { sentAt: 123456 } });
  });

  test('SPEC-0023 CA-07: fechada com 4000 nao reconecta por backoff; bridge.json novo reconecta', async () => {
    const s = setup();
    const t = await s.connect();
    t.h.onClose(4000);
    expect(s.statuses.at(-1)).toBe(false);
    await s.timers.advance(120000);
    expect(s.transports).toHaveLength(1);
    s.svc.onDiscoveryChanged();
    await s.timers.advance(300);
    expect(s.transports).toHaveLength(2);
  });

  test('SPEC-0023 CA-07: outro codigo de fechamento segue o backoff', async () => {
    const s = setup();
    const t = await s.connect();
    t.h.onClose(1000);
    await s.timers.advance(1000);
    expect(s.transports).toHaveLength(2);
  });

  test('SPEC-0024 CA-04: usa a primeira configuracao dart/launch do launch.json', async () => {
    const launch = { 'file:///ws': [{ type: 'node', request: 'launch', name: 'x' }, { type: 'dart', request: 'attach', name: 'y' }, { type: 'dart', request: 'launch', name: 'app' }] };
    const s = setup({ launch });
    const t = await s.connect();
    t.receive({ jsonrpc: '2.0', id: 3, method: 'ide.startDebugging', params: { workspaceFolder: 'file:///ws' } });
    await flush();
    expect(s.started).toEqual([['file:///ws', 'app']]);
    expect(t.sent.at(-1)).toEqual({ jsonrpc: '2.0', id: 3, result: { started: true } });
  });

  test('SPEC-0024 CA-05: sem launch.json usa a configuracao padrao', async () => {
    const s = setup();
    const t = await s.connect();
    t.receive({ jsonrpc: '2.0', id: 3, method: 'ide.startDebugging', params: { workspaceFolder: 'file:///ws' } });
    await flush();
    expect(s.started).toEqual([['file:///ws', { type: 'dart', request: 'launch', name: 'Flutter' }]]);
  });

  test('SPEC-0024 CA-07: pasta de outra janela responde -32020', async () => {
    const s = setup();
    const t = await s.connect();
    t.receive({ jsonrpc: '2.0', id: 3, method: 'ide.startDebugging', params: { workspaceFolder: 'file:///other' } });
    await flush();
    expect(t.sent.at(-1).error.code).toBe(-32020);
    expect(s.started).toEqual([]);
  });

  test('SPEC-0026 CA-02: sem configuration.deviceName o campo nao e enviado', async () => {
    expect(deviceNameOf({ type: 'dart' })).toBeUndefined();
    expect(deviceNameOf({ deviceName: '  ' })).toBeUndefined();
    expect(deviceNameOf({ deviceName: 'Pixel 8' })).toBe('Pixel 8');
    const s = setup();
    const t = await s.connect();
    s.svc.onSessionStarted({ sessionId: 'a', name: 'app', deviceName: deviceNameOf({}) });
    expect(t.sent.at(-1)).toEqual({ jsonrpc: '2.0', method: 'session.started', params: { sessionId: 'a', name: 'app' } });
    s.svc.onSessionStarted({ sessionId: 'b', name: 'app', deviceName: 'Pixel 8' });
    expect(t.sent.at(-1).params.deviceName).toBe('Pixel 8');
  });

  test('SPEC-0026 CA-07: ide.listSessions apos reconexao traz deviceName', async () => {
    const s = setup();
    s.svc.onSessionStarted({ sessionId: 'a', name: 'app', deviceName: 'Pixel 8' });
    s.svc.onSessionStarted({ sessionId: 'b', name: 'web' });
    const t = await s.connect();
    t.h.onClose(1006);
    await s.timers.advance(1000);
    const t2 = s.transports.at(-1)!;
    t2.h.onOpen();
    t2.receive({ jsonrpc: '2.0', id: t2.sent[0].id, result: { flaskVersion: '1' } });
    t2.receive({ jsonrpc: '2.0', id: 9, method: 'ide.listSessions' });
    await flush();
    expect(t2.sent.at(-1).result.sessions).toEqual([{ sessionId: 'a', name: 'app', deviceName: 'Pixel 8' }, { sessionId: 'b', name: 'web' }]);
    expect(t).not.toBe(t2);
  });

  test('SPEC-0001 CA-12: clique em desconectado reconecta na hora', async () => {
    const s = setup({ alive: false });
    s.svc.start();
    await flush();
    await s.timers.advance(1000);
    s.state.alive = true;
    s.svc.reconnectNow();
    await s.timers.advance(0);
    expect(s.transports).toHaveLength(1);
  });

  test('SPEC-0001 CA-10: ide.openLocation resolve package: pelo package_config.json', async () => {
    const cfg = JSON.stringify({ packages: [{ name: 'foo', rootUri: '../../foo', packageUri: 'lib/' }, { name: 'app', rootUri: '../' }] });
    const files = { 'file:///ws/app/.dart_tool/package_config.json': cfg };
    const s = setup({ files, existing: new Set(['file:///ws/foo/lib/src/a.dart', 'file:///ws/app/main.dart']) });
    s.svc.onSessionStarted({ sessionId: 'a', name: 'app', workspaceFolder: 'file:///ws/app' });
    const t = await s.connect();
    t.receive({ jsonrpc: '2.0', id: 1, method: 'ide.openLocation', params: { uri: 'package:foo/src/a.dart', line: 10, column: 3 } });
    await flush();
    t.receive({ jsonrpc: '2.0', id: 2, method: 'ide.openLocation', params: { uri: 'file:///ws/app/main.dart', line: 2 } });
    await flush();
    t.receive({ jsonrpc: '2.0', id: 3, method: 'ide.openLocation', params: { uri: 'package:nope/x.dart', line: 1 } });
    await flush();
    t.receive({ jsonrpc: '2.0', id: 4, method: 'ide.openLocation', params: { uri: 'file:///missing.dart', line: 1 } });
    await flush();
    expect(s.opened).toEqual([['file:///ws/foo/lib/src/a.dart', 10, 3], ['file:///ws/app/main.dart', 2, undefined]]);
    expect(t.sent.slice(1).map((m) => m.result ?? m.error.code)).toEqual([{}, {}, -32010, -32010]);
  });

  test('SPEC-0001 CA-07: cliente real contra servidor ws em processo (hello -> listSessions -> notificacao)', async () => {
    const wss = new WebSocketServer({ host: '127.0.0.1', port: 0, path: '/bridge' });
    await new Promise((r) => wss.once('listening', r));
    const port = (wss.address() as AddressInfo).port;
    const received: any[] = [];
    let origin: string | undefined = 'unset';
    const done = new Promise<void>((resolve) => {
      wss.on('connection', (sock, req) => {
        origin = req.headers.origin;
        sock.on('message', (d) => {
          const m = JSON.parse(d.toString());
          received.push(m);
          if (m.method === 'bridge.hello') {
            sock.send(JSON.stringify({ jsonrpc: '2.0', id: m.id, result: { flaskVersion: 'x' } }));
            sock.send(JSON.stringify({ jsonrpc: '2.0', id: 99, method: 'ide.listSessions' }));
          } else if (m.method === 'session.started') resolve();
        });
      });
    });
    const svc = new BridgeService({
      discovery: { readFile: async () => JSON.stringify({ protocolVersion: 1, port, token: 't', pid: 1 }), isPidAlive: () => true },
      transport: wsTransport,
      timers: { setTimeout, clearTimeout: (h) => clearTimeout(h as NodeJS.Timeout) },
      ide: { readText: async () => undefined, open: async () => true, launchConfigurations: async () => [], startDebugging: async () => false },
      ideInfo: { name: 'vscode', version: '1', workspaceFolders: () => [] },
      status: { setConnected: () => {} },
      logger: { log: () => {} },
    });
    svc.onSessionStarted({ sessionId: 's0', name: 'pre' });
    svc.start();
    await vi_waitFor(() => received.some((m) => m.id === 99 && m.result));
    svc.onSessionStarted({ sessionId: 's1', name: 'late' });
    await done;
    expect(origin).toBeUndefined();
    expect(received.find((m) => m.id === 99).result.sessions).toEqual([{ sessionId: 's0', name: 'pre' }]);
    svc.dispose();
    wss.close();
  });
});

async function vi_waitFor(cond: () => boolean) {
  for (let i = 0; i < 200 && !cond(); i++) await new Promise((r) => setTimeout(r, 10));
  expect(cond()).toBe(true);
}
