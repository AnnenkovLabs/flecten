import { mkdir, readdir } from "node:fs/promises";
import { join } from "node:path";
import { MoveIdSchema } from "../../shared/moves";
import { setProjectTrust } from "../../shared/project-index.cjs";
import { inspectStorageMigration } from "../store/storage-migration/index";
import { canonicalPath } from "../util/canonical-path";

/** What Flecten keeps in a project folder, under its present and former names. */
export const STATE_FOLDERS = [".flecten", ".flecten-scratch", ".flecten-migration", ".liquid"];

/** Where the package of a move lies on the computer that runs the command. */
export const movesDir = (profile: string, id: string): string =>
  join(profile, "moves", MoveIdSchema.parse(id));

/** Says that the folder at the target was made for this move. */
export const folderRecord = (profile: string, id: string): string =>
  `${movesDir(profile, id)}.folder.json`;

/** Makes `path`, or the first of `path-2`, `path-3` that is still free. */
export async function newFolder(path: string): Promise<string> {
  for (let n = 1; ; n += 1) {
    const next = n === 1 ? path : `${path}-${n}`;
    try {
      await mkdir(next);
      return canonicalPath(next);
    } catch (error) {
      if ((error as NodeJS.ErrnoException).code !== "EEXIST" || n > 1000) throw error;
    }
  }
}

/** Lists a folder a chat was moved into as the person's trusted project. */
export async function rememberFolder(profile: string, path: string): Promise<void> {
  // Accepts the empty data folder now: listing the project creates one the runtime would not trust.
  await inspectStorageMigration([path]);
  // The person chose to move their own project.
  setProjectTrust(profile, path, "trusted");
}

/** Nothing but Git, state without a chat and empty folders: nobody put anything there by hand. */
export async function bare(path: string): Promise<boolean> {
  for (const entry of await readdir(path, { withFileTypes: true })) {
    if (entry.name === ".flecten") {
      // Every chat has its own folder there; the list of them is a file that exists without any.
      const state = join(path, entry.name, "sessions");
      const sessions = await readdir(state, { withFileTypes: true }).catch(() => []);
      if (sessions.some((session) => session.isDirectory())) return false;
      continue;
    }
    if (entry.name === ".git" || STATE_FOLDERS.includes(entry.name)) continue;
    if (!entry.isDirectory() || !(await bare(join(path, entry.name)))) return false;
  }
  return true;
}
