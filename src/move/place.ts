import { existsSync } from "node:fs";
import { mkdir, readdir, rm } from "node:fs/promises";
import { isAbsolute, join, relative } from "node:path";
import { z } from "zod";
import type { MoveManifest } from "../../shared/moves";
import type { SandboxManager } from "../sandbox/manager";
import { newSandboxId } from "../sandbox/registry";
import { listCheckouts, SANDBOX_BRANCH_PREFIX } from "../sandbox/worktree";
import { canonicalPath } from "../util/canonical-path";
import { verifyBundle } from "./chat";
import { MoveError } from "./error";
import { folderRecord, newFolder, STATE_FOLDERS } from "./folder";
import {
  type Folder,
  findRepo,
  head,
  headRef,
  merging,
  openFolder,
  present,
  rootCommit,
  type Snapshot,
  snapshot,
} from "./folder-state";
import { gitIn, line, mustGit, nul, tryGit } from "./git";
import type { Mark } from "./mark";
import { refsOf } from "./pack";

const nullable = z.string().nullable();

/** What a land is about to change, written before it does, so that it can be taken back. */
export const JournalSchema = z.object({
  place: z.enum(["returned", "folder", "sandbox"]),
  /** Project folder that keeps the chat: a folder inside, or next to, the one asked. */
  cwd: z.string(),
  /** The land made `cwd` next to the asked folder, so taking it back removes it. */
  made: z.boolean(),
  folder: z.string(),
  sandbox: nullable,
  /** Branch that gets `tip`, and where it was before; null when HEAD is detached. */
  branch: nullable,
  branchBefore: nullable,
  head: z.object({ ref: nullable, commit: nullable }).nullable(),
  /** Trees of the folder before and after; null when no file is written. */
  before: nullable,
  work: nullable,
  tip: nullable,
  indexBefore: nullable,
});
export type Journal = z.infer<typeof JournalSchema>;

export interface LandContext {
  cwd: string;
  profile: string;
  sessionId: string;
  /** Package folder and a scratch folder inside it. */
  dir: string;
  scratch: string;
  manifest: MoveManifest;
  signal: AbortSignal;
  sandboxes: SandboxManager;
}

export interface Plan {
  journal: Journal;
  /** Absent when no file is written. */
  files?: { folder?: Folder; before?: Snapshot };
}

const same = (left: string | undefined, right: string) =>
  left !== undefined && canonicalPath(left) === canonicalPath(right);

const untouched = (place: Journal["place"], folder: string, cwd: string): Plan => ({
  journal: {
    place,
    cwd,
    made: false,
    folder,
    sandbox: null,
    branch: null,
    branchBefore: null,
    head: null,
    before: null,
    work: null,
    tip: null,
    indexBefore: null,
  },
});

export const code = (ctx: LandContext) => {
  if (!ctx.manifest.git) throw new MoveError("failed", "The package has no files.");
  return ctx.manifest.git;
};

/** Brings the commits of the package into the repository and checks what they would write. */
export async function fetchCode(folder: Folder, ctx: LandContext): Promise<void> {
  const { tip, work, index } = code(ctx);
  const refs = refsOf(ctx.manifest.id);
  const file = join(ctx.dir, "code.bundle");
  await verifyBundle(folder.git, file);
  await mustGit(folder.git, ["fetch", "--quiet", "--no-tags", file, `+${refs}/*:${refs}/*`]);
  const parents = await line(folder.git, ["rev-list", "--parents", "-n", "1", `${refs}/work`]);
  const staged = await line(folder.git, ["rev-parse", `${refs}/index^{tree}`]);
  if (parents !== `${work} ${tip}` || staged !== index)
    throw new MoveError("failed", "The package does not match its description.");
  const bad = (path: string) => new MoveError("failed", `The package would write ${path}.`);
  for (const tree of [tip, work, index]) {
    const listed = await mustGit(folder.git, ["ls-tree", "-r", "-z", "--full-tree", tree]);
    for (const entry of nul(listed)) {
      const path = entry.slice(entry.indexOf("\t") + 1);
      const parts = path.split("/");
      if (parts.some((part) => ["", ".", "..", ".git"].includes(part.toLowerCase())))
        throw bad(path);
    }
  }
  // Committed state files are the project's own; uncommitted ones never travel.
  for (const tree of [work, index]) {
    const changed = await mustGit(folder.git, ["diff-tree", "-r", "-z", "--name-only", tip, tree]);
    const path = nul(changed).find((p) => p.split("/").some((s) => STATE_FOLDERS.includes(s)));
    if (path) throw bad(path);
  }
}

export async function dropRefs(folder: Folder, moveId: string): Promise<void> {
  for (const name of ["tip", "work", "index"])
    await tryGit(folder.git, ["update-ref", "-d", `${refsOf(moveId)}/${name}`]);
}

export async function commitOf(folder: Folder, ref: string): Promise<string | null> {
  const found = await tryGit(folder.git, ["rev-parse", "--verify", "--quiet", `${ref}^{commit}`]);
  return found.ok ? found.stdout.trim() : null;
}

const descends = async (folder: Folder, from: string, to: string) =>
  (await tryGit(folder.git, ["merge-base", "--is-ancestor", from, to])).ok;

/** A branch may take `tip` when nobody has it checked out and nothing on it gets lost. */
async function branchFree(folder: Folder, branch: string, tip: string): Promise<boolean> {
  if ((await listCheckouts(folder)).some((checkout) => checkout.branch === branch)) return false;
  const at = await commitOf(folder, `refs/heads/${branch}`);
  return at === null || descends(folder, at, tip);
}

/** The folder as it is, plus the ignored files the package would write over. */
export async function beforeSnapshot(folder: Folder, ctx: LandContext): Promise<Snapshot> {
  const plain = await snapshot(folder, join(ctx.scratch, "plain"));
  const extras = await present(folder, plain.work, code(ctx).work);
  return extras.length ? snapshot(folder, join(ctx.scratch, "before"), extras) : plain;
}

async function journalOf(
  folder: Folder,
  ctx: LandContext,
  place: Journal["place"],
  /** Where the chat will work, and the project folder that keeps it. */
  at: { folder: string; cwd: string; made?: boolean },
  branch: string | null,
  before: Snapshot,
): Promise<Plan> {
  const { tip, work } = code(ctx);
  // A package without history moves no branch, and leaves the Git state of a folder with one.
  const rootless = tip === (await rootCommit(folder));
  const moved = folder.own && !rootless ? branch : null;
  const git = folder.own && !(rootless && (await head(folder)));
  return {
    files: { folder, before },
    journal: {
      place,
      cwd: at.cwd,
      made: at.made ?? false,
      folder: at.folder,
      sandbox: null,
      branch: moved,
      branchBefore: moved ? await commitOf(folder, `refs/heads/${moved}`) : null,
      head: git ? { ref: await headRef(folder), commit: await head(folder) } : null,
      before: before.work,
      work,
      tip,
      indexBefore: git ? before.index : null,
    },
  };
}

/** Back into the folder the chat left, only when nothing has changed there since. */
async function returned(ctx: LandContext, mark: Mark): Promise<Plan | undefined> {
  const { left } = mark;
  if (!left) return undefined;
  const { tip, work, branch: sent } = code(ctx);
  // The branch this copy of the work was on may have another name here.
  const branch = mark.renamed && mark.renamed.from === sent ? mark.renamed.to : sent;
  const folder = await openFolder(left.folder, ctx.scratch, ctx.signal);
  const root = await rootCommit(folder);
  if (folder.own && (((await head(folder)) ?? root) !== left.tip || (await merging(folder))))
    return undefined;
  const carried = (mark.carried ?? []).filter((path) => existsSync(join(folder.top, path)));
  const current = await snapshot(folder, join(ctx.scratch, "current"), carried);
  if (current.work !== left.tree) return undefined;
  await fetchCode(folder, ctx);
  // Histories are compared when both sides have one; without it only the files travel.
  if (folder.own && tip !== root) {
    if (left.tip !== root && !(await descends(folder, left.tip, tip))) return undefined;
    if (branch && (await headRef(folder)) !== `refs/heads/${branch}`) {
      if (!(await branchFree(folder, branch, tip))) return undefined;
    }
  }
  // An ignored file that did not leave with the chat and differs here was changed here.
  const plain = await snapshot(folder, join(ctx.scratch, "plain"));
  for (const path of await present(folder, plain.work, work)) {
    if (carried.includes(path)) continue;
    const here = await line(folder.git, ["hash-object", "--", path]);
    if (here !== (await line(folder.git, ["rev-parse", `${work}:${path}`]))) return undefined;
  }
  const before = await beforeSnapshot(folder, ctx);
  const at = { folder: left.folder, cwd: ctx.cwd };
  return journalOf(folder, ctx, "returned", at, branch, before);
}

/** A repository for the package, at a folder that holds nothing yet. */
async function initRepo(path: string, ctx: LandContext): Promise<Folder> {
  const format = code(ctx).tip.length === 64 ? "sha256" : "sha1";
  await mustGit(gitIn(path, ctx.signal), ["init", "--quiet", `--object-format=${format}`]);
  const repo = await findRepo(path, ctx.signal);
  if (!repo) throw new MoveError("failed", `git could not set up ${path}.`);
  return repo;
}

/** The folder made for a move is SHA-1 before anybody knows what will arrive. */
async function matchFormat(folder: Folder, ctx: LandContext): Promise<Folder> {
  const format = await line(folder.git, ["rev-parse", "--show-object-format"]);
  if ((code(ctx).tip.length === 64) === (format === "sha256")) return folder;
  if (!existsSync(folderRecord(ctx.profile, ctx.manifest.id)))
    throw new MoveError("folder", `${folder.top} uses another Git object format.`);
  await rm(join(folder.top, ".git"), { recursive: true });
  return initRepo(folder.top, ctx);
}

/** The project inside a repository made for this move: the same subfolder as where it was. */
function projectIn(folder: Folder, ctx: LandContext): string {
  const { prefix } = code(ctx);
  if (!prefix || !existsSync(folderRecord(ctx.profile, ctx.manifest.id))) return ctx.cwd;
  const path = join(folder.top, prefix);
  const inside = relative(folder.top, path);
  if (inside.startsWith("..") || isAbsolute(inside))
    throw new MoveError("failed", "The package does not match its description.");
  return path;
}

/** Where the files of the chat go. Nothing of the user changes here. */
export async function plan(ctx: LandContext, mark: Mark | undefined): Promise<Plan> {
  const { cwd, manifest, signal } = ctx;
  const bound = await ctx.sandboxes.forSession(ctx.sessionId);
  const left = mark?.state === "left" ? mark.left : null;
  const back =
    left && existsSync(left.folder) && (same(cwd, left.folder) || same(bound?.path, left.folder));
  if (!manifest.git) {
    const at = back ? left.folder : cwd;
    return untouched(back ? "returned" : "folder", at, cwd);
  }
  if (back && mark) {
    const found = await returned(ctx, mark);
    if (found) return found;
  }
  let target = await findRepo(cwd, signal);
  if (target && (await head(target))) {
    await fetchCode(target, ctx);
    const { tip, branch } = manifest.git;
    const sandbox = newSandboxId();
    const name =
      branch && (await branchFree(target, branch, tip))
        ? branch
        : `${SANDBOX_BRANCH_PREFIX}${sandbox}`;
    const { journal } = untouched("sandbox", cwd, cwd);
    const branchBefore = await commitOf(target, `refs/heads/${name}`);
    return {
      journal: { ...journal, sandbox, branch: name, branchBefore, tip, work: manifest.git.work },
      files: {},
    };
  }
  // A folder without Git that changed meanwhile stays as it is: the chat gets one next to it.
  const made = Boolean(back);
  let home = cwd;
  if (made) {
    home = await newFolder(cwd);
    target = await initRepo(home, ctx);
  } else {
    await mkdir(cwd, { recursive: true });
    const empty = (await readdir(cwd)).every((name) => STATE_FOLDERS.includes(name));
    if (!target && !empty)
      throw new MoveError("folder", `${cwd} is not empty and has no Git history to add to.`);
    target = target ? await matchFormat(target, ctx) : await initRepo(cwd, ctx);
    if (same(cwd, target.top)) home = projectIn(target, ctx);
  }
  await fetchCode(target, ctx);
  const before = await snapshot(target, join(ctx.scratch, "before"));
  if (before.work !== (await line(target.git, ["mktree"], "")))
    throw new MoveError("folder", `${target.top} is not empty and has no commit to start from.`);
  const at = { folder: home, cwd: home, made };
  return journalOf(target, ctx, "folder", at, manifest.git.branch, before);
}
