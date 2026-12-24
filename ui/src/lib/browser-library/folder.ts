/**
 * The chosen folder, from one of its files: a folder field names each file relative to the
 * folder's parent, with `/` on every system.
 */
export function folderOf(path: string, relative: string): string {
  const [name = ""] = relative.split("/");
  return path.slice(0, path.length - relative.length + name.length);
}
