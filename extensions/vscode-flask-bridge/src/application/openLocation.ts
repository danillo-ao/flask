import { resolvePackageUri } from '../domain/packageUri';
import type { IdePort } from './ports';

export const ERR_NOT_FOUND = -32010;

export class RpcError extends Error {
  constructor(readonly code: number, message: string) {
    super(message);
  }
}

export interface OpenLocationParams {
  uri: string;
  line: number;
  column?: number;
}

export async function openLocation(
  p: OpenLocationParams,
  ide: IdePort,
  workspaceFolders: string[],
): Promise<void> {
  let target: string | undefined = p.uri;
  if (p.uri.startsWith('package:')) {
    target = undefined;
    for (const wf of workspaceFolders) {
      const dir = `${wf.replace(/\/$/, '')}/.dart_tool/`;
      const cfg = await ide.readText(`${dir}package_config.json`);
      target = cfg === undefined ? undefined : resolvePackageUri(p.uri, cfg, dir);
      if (target) break;
    }
  } else if (!p.uri.startsWith('file:')) {
    target = undefined;
  }
  if (!target || !(await ide.open(target, p.line, p.column))) {
    throw new RpcError(ERR_NOT_FOUND, `not found: ${p.uri}`);
  }
}
