import { readFile } from "node:fs/promises";
import { hashBytes } from "../../store/checkpoints/fs";
import type { ToolContext } from "../types";

/**
 * For the error of a stale file: the session that wrote exactly what the file holds now, if a
 * checkpoint says so. `display` is the path as the checkpoint recorded it.
 */
export async function changedBy(
  context: {
    checkpoints?: ToolContext["checkpoints"] | undefined;
    sessionId?: string | undefined;
  },
  path: string,
  display: string,
): Promise<string> {
  try {
    const hash = hashBytes(await readFile(path));
    const wrote = (await context.checkpoints?.list())?.find(
      (entry) =>
        !entry.command &&
        entry.sessionId !== undefined &&
        entry.sessionId !== context.sessionId &&
        entry.files.some((file) => file.path === display && file.afterHash === hash),
    );
    return wrote
      ? ` Session ${wrote.sessionId} wrote what it holds now; who_changed_file says which chat that is.`
      : "";
  } catch {
    return "";
  }
}
