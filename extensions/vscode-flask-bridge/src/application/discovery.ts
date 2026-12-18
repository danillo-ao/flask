import type { BridgeInfo } from './ports';

export interface DiscoveryDeps {
  readFile(): Promise<string | undefined>;
  isPidAlive(pid: number): boolean;
}

/** Reads bridge.json; undefined when missing, malformed, incomplete or the pid is dead. */
export async function readBridgeInfo(deps: DiscoveryDeps): Promise<BridgeInfo | undefined> {
  const text = await deps.readFile();
  if (text === undefined) return undefined;
  let j: Partial<BridgeInfo> | null;
  try {
    j = JSON.parse(text) as Partial<BridgeInfo> | null;
  } catch {
    return undefined;
  }
  if (
    !j ||
    typeof j.protocolVersion !== 'number' ||
    typeof j.port !== 'number' ||
    typeof j.token !== 'string' ||
    typeof j.pid !== 'number'
  ) {
    return undefined;
  }
  return deps.isPidAlive(j.pid) ? (j as BridgeInfo) : undefined;
}
