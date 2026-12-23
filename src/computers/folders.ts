import { readdir, stat } from "node:fs/promises";
import { homedir } from "node:os";
import { dirname, isAbsolute, join, resolve } from "node:path";
import type { ComputerFolders } from "../../shared/computers";
import { DaemonError } from "../daemon/problem";

export async function folders(path = homedir()): Promise<ComputerFolders> {
  const invalid = () => new DaemonError(422, "invalid_workspace", "Cannot read the folder.");
  if (!isAbsolute(path)) throw invalid();
  const directory = resolve(path);
  const entries = await readdir(directory, { withFileTypes: true }).catch(() => {
    throw invalid();
  });
  const sorted = entries
    .filter(
      (entry) => !entry.name.startsWith(".") && (entry.isDirectory() || entry.isSymbolicLink()),
    )
    .sort((left, right) => left.name.localeCompare(right.name));
  const children: ComputerFolders["folders"] = [];
  for (const entry of sorted) {
    const child = join(directory, entry.name);
    if (entry.isSymbolicLink() && !(await stat(child).catch(() => null))?.isDirectory()) continue;
    const repository = await stat(join(child, ".git")).then(
      () => true,
      () => false,
    );
    children.push({ name: entry.name, path: child, repository });
    if (children.length === 500) break;
  }
  const parent = dirname(directory);
  return { path: directory, parent: parent === directory ? null : parent, folders: children };
}
