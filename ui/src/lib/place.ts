/** Where a folder lives: absent for this computer, `server`, or the id of an added computer. */
export interface Place {
  path: string;
  location?: string | undefined;
}

/**
 * One key for one folder. Two computers often have the same path, so everything that remembers a
 * folder (sidebar rows, drafts, waits) uses this and not the path. A folder of this computer keeps
 * its bare path, which is what older preferences hold.
 */
export function placeKey(path: string, location?: string): string {
  return location ? `${location}:${path}` : path;
}
