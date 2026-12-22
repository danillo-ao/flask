import WebSocket from 'ws';
import type { TransportFactory } from '../application/ports';

const MAX_MESSAGE_BYTES = 1024 * 1024;

export const wsTransport: TransportFactory = (port, h) => {
  // The ws client sends no Origin header by default (Flask rejects it with 403).
  const ws = new WebSocket(`ws://127.0.0.1:${port}/bridge`, { maxPayload: MAX_MESSAGE_BYTES });
  ws.on('open', () => h.onOpen());
  ws.on('message', (data) => h.onMessage(data.toString()));
  ws.on('close', (code) => h.onClose(code));
  ws.on('error', () => {}); // 'close' follows; no details (never leak the token)
  return { send: (t) => ws.send(t), close: () => ws.close() };
};
