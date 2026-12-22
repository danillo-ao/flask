export interface DartSession {
  sessionId: string;
  name: string;
  workspaceFolder?: string;
  vmServiceUri?: string;
  /** `configuration.deviceName` of the dart session; absent when VS Code did not set it (SPEC-0026). */
  deviceName?: string;
}

/** The device name of a debug configuration, or undefined when missing or blank. */
export function deviceNameOf(configuration: unknown): string | undefined {
  const d = (configuration as { deviceName?: unknown } | null | undefined)?.deviceName;
  return typeof d === 'string' && d.trim().length > 0 ? d : undefined;
}

/** In-memory registry of active `dart` debug sessions (kept even with Flask down). */
export class SessionRegistry {
  private readonly map = new Map<string, DartSession>();

  /** Returns true when the session is new. */
  start(s: DartSession): boolean {
    if (this.map.has(s.sessionId)) return false;
    this.map.set(s.sessionId, { ...s });
    return true;
  }

  /** vmServiceUri is assigned at most once; returns true when it was set now. */
  setVmServiceUri(sessionId: string, uri: string): boolean {
    const s = this.map.get(sessionId);
    if (!s || s.vmServiceUri) return false;
    s.vmServiceUri = uri;
    return true;
  }

  end(sessionId: string): boolean {
    return this.map.delete(sessionId);
  }

  get(sessionId: string): DartSession | undefined {
    return this.map.get(sessionId);
  }

  list(): DartSession[] {
    return [...this.map.values()].map((s) => ({ ...s }));
  }
}

/** Extracts vmServiceUri from a DAP `dart.debuggerUris` event, else undefined. */
export function extractVmServiceUri(message: unknown): string | undefined {
  const m = message as { type?: unknown; event?: unknown; body?: { vmServiceUri?: unknown } } | null;
  if (m?.type !== 'event' || m.event !== 'dart.debuggerUris') return undefined;
  const uri = m.body?.vmServiceUri;
  return typeof uri === 'string' && uri.length > 0 ? uri : undefined;
}
