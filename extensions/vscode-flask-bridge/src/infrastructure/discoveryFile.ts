import * as fs from 'node:fs';
import * as os from 'node:os';
import * as path from 'node:path';
import type { DiscoveryDeps } from '../application/discovery';

export const BRIDGE_DIR = path.join(os.homedir(), 'Library', 'Application Support', 'Flask');
const FILE = 'bridge.json';

export const fsDiscovery: DiscoveryDeps = {
  async readFile() {
    try {
      return await fs.promises.readFile(path.join(BRIDGE_DIR, FILE), 'utf8');
    } catch {
      return undefined;
    }
  },
  isPidAlive(pid) {
    try {
      process.kill(pid, 0);
      return true;
    } catch (e) {
      return (e as NodeJS.ErrnoException).code === 'EPERM'; // exists, owned by someone else
    }
  },
};

/** Watches the directory (the file is replaced/created, so watching the file is unreliable). */
export function watchDiscovery(onChange: () => void): { dispose(): void } {
  fs.mkdirSync(BRIDGE_DIR, { recursive: true, mode: 0o700 });
  const w = fs.watch(BRIDGE_DIR, (_e, name) => {
    if (!name || name === FILE) onChange();
  });
  w.on('error', () => {});
  return { dispose: () => w.close() };
}
