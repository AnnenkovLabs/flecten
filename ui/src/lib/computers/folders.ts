import type { ComputerFolders } from "../../../../shared/computers";

/** Git repositories first, then by name; the filter matches any part of the name. */
export function visibleFolders(
  folders: ComputerFolders["folders"],
  query: string,
): ComputerFolders["folders"] {
  const needle = query.trim().toLocaleLowerCase();
  return folders
    .filter((folder) => folder.name.toLocaleLowerCase().includes(needle))
    .sort(
      (left, right) =>
        Number(right.repository) - Number(left.repository) || left.name.localeCompare(right.name),
    );
}
