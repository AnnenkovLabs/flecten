import { existsSync } from "node:fs";
import { dirname, join, resolve } from "node:path";

/**
 * Flecten's own source, which a line reads to give directions: `source/` beside the packaged
 * agent (desktop resources, server package, background service), the repository in development.
 */
export function flectenSource(
  execPath = process.execPath,
  standalone = Bun.isStandaloneExecutable,
): string | undefined {
  const beside = dirname(execPath);
  // The last candidate of a standalone agent is the repository of one built into `dist/`.
  const roots = standalone
    ? [join(beside, "source"), dirname(beside)]
    : [resolve(import.meta.dir, "../..")];
  return roots.find((root) => existsSync(join(root, "ui", "src", "lib")));
}
