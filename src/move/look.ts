import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { type MoveErrorCode, type MoveLook, MoveLookSchema } from "../../shared/moves";
import { repositoryOf } from "../git/origin";
import { readTolerant } from "../store/events/envelope";
import { sessionPaths } from "../store/paths";
import { loadQueue } from "../store/queue";
import { MoveError } from "./error";
import {
  checkSubmodules,
  type Folder,
  findRepo,
  headRef,
  includable,
  inspectFolder,
  merging,
  shadowFolder,
} from "./folder-state";
import { mustGit, nul } from "./git";

/** As `provider/model`, the way a computer lists its connected models. */
async function lastModel(cwd: string, sessionId: string): Promise<string | null> {
  let model: string | null = null;
  for (const { event } of (await readTolerant(sessionPaths(cwd, sessionId).events)).envelopes) {
    if (event.type === "model.selected" || event.type === "session.started")
      model = `${event.provider}/${event.model}`;
  }
  return model;
}

/** What the person should know before moving. Reads only. */
export async function lookAt(input: {
  cwd: string;
  folder: string;
  sessionId: string;
  title: string;
  problems: MoveErrorCode[];
}): Promise<MoveLook> {
  const { cwd, sessionId, problems } = input;
  const signal = AbortSignal.timeout(60_000);
  const scratch = await mkdtemp(join(tmpdir(), "flecten-move-"));
  let branch: string | null = null;
  let repository: string | null = null;
  let changed = 0;
  let ignored: string[] = [];
  const note = (error: unknown) => {
    if (!(error instanceof MoveError) || error.code === "chat_moved") throw error;
    problems.push(error.code);
  };
  try {
    const repo = await findRepo(input.folder, signal);
    const folder: Folder = repo ?? (await shadowFolder(input.folder, scratch, signal));
    if (repo) {
      if (await merging(repo)) problems.push("merge");
      await checkSubmodules(repo).catch(note);
      const status = ["status", "--porcelain", "-z", "--untracked-files=all", "--no-renames"];
      changed = nul(await mustGit(repo.git, status)).length;
      branch = (await headRef(repo))?.slice("refs/heads/".length) ?? null;
      repository = await repositoryOf(input.folder);
    } else await inspectFolder(folder);
    ignored = (await includable(folder)).slice(0, 200);
  } catch (error) {
    note(error);
  } finally {
    await rm(scratch, { recursive: true, force: true });
  }
  return MoveLookSchema.parse({
    problems,
    title: input.title,
    branch,
    changed,
    repository,
    ignored,
    queued: (await loadQueue(cwd, sessionId))?.items.length ?? 0,
    model: await lastModel(cwd, sessionId),
  });
}
