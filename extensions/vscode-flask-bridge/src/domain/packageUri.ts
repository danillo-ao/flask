interface PackageConfig {
  packages?: { name: string; rootUri: string; packageUri?: string }[];
}

/**
 * Resolves `package:name/path` to a file URI using the text of
 * `.dart_tool/package_config.json`. `configDirUri` is the file URI of the
 * `.dart_tool/` directory (relative rootUris resolve against it).
 */
export function resolvePackageUri(packageUri: string, configText: string, configDirUri: string): string | undefined {
  const m = /^package:([^/]+)\/(.+)$/.exec(packageUri);
  if (!m) return undefined;
  let config: PackageConfig;
  try {
    config = JSON.parse(configText) as PackageConfig;
  } catch {
    return undefined;
  }
  const pkg = config.packages?.find((p) => p.name === m[1]);
  if (!pkg) return undefined;
  const withSlash = (u: string) => (u.endsWith('/') ? u : `${u}/`);
  const root = new URL(withSlash(pkg.rootUri), withSlash(configDirUri));
  const lib = new URL(withSlash(pkg.packageUri ?? '.'), root);
  return new URL(m[2]!, lib).toString();
}
