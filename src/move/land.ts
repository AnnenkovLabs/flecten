import { existsSync } from "node:fs";
import { mkdir, readFile, rename, rm } from "node:fs/promises";
import { join } from "node:path";
import { z } from "zod";
import {
  MoveIdSchema,
  type MoveLanded,
  MoveLandedSchema,
  type MoveManifest,
  MoveManifestSchema,
} from "../../shared/moves";
import { removeProject } from "../../shared/project-index.cjs";
import { serialized } from "../sandbox/git";
import type { SandboxManager } from "../sandbox/manager";
import { projectPaths, sessionPaths } from "../store/paths";
import { atomicWrite } from "../util/atomic";
import { apply, undo } from "./apply";
import { unpackChatBundle } from "./chat";
import { MoveError } from "./error";
import { movesDir, rememberFolder } from "./folder";
import { findRepo } from "./folder-state";
import { MARK_FILE, type Mark, readMark } from "./mark";
import { describeFile } from "./pack";
import { dropRefs, type Journal, JournalSchema, type LandContext, plan } from "./place";

const ReceiptSchema = z.object({
  /** This computer gave up on the move: it never lands here. */
  closed: z.boolean().optional(),
  landed: MoveLandedSchema.optional(),
  /** A land under way. */
  pending: z.object({ manifest: MoveManifestSchema, journal: JournalSchema }).optional(),
});
type Receipt = z.infer<typeof ReceiptSchema>;
const UNDO_MS = 5 * 60_000;

export interface LandHost {
  cwd: string;
  profile: string;
  sandboxes: () => Promise<SandboxManager>;
  /** Removes the old copy of a chat the way the person's delete does. */
  deleteSession(id: string): Promise<unknown>;
}

const receiptPath = (cwd: string, id: string) =>
  join(projectPaths(cwd).flecten, "moves", `${MoveIdSchema.parse(id)}.json`);

async function readReceipt(cwd: string, id: string): Promise<Receipt> {
  const text = await readFile(receiptPath(cwd, id), "utf8").catch(
    (error: NodeJS.ErrnoException) => {
      if (error.code === "ENOENT") return undefined;
      throw error;
    },
  );
  return text === undefined ? {} : ReceiptSchema.parse(JSON.parse(text));
}

const writeReceipt = (cwd: string, id: string, receipt: Receipt) =>
  atomicWrite(receiptPath(cwd, id), `${JSON.stringify(receipt)}\n`, 0o600);

function landedOf(id: string, sessionId: string, journal: Journal): MoveLanded {
  return {
    id,
    sessionId,
    cwd: journal.cwd,
    folder: journal.folder,
    branch: journal.branch,
    place: journal.place,
    at: new Date().toISOString(),
  };
}

async function context(
  host: LandHost,
  manifest: MoveManifest,
  signal: AbortSignal,
): Promise<LandContext> {
  const dir = movesDir(host.profile, manifest.id);
  const scratch = join(dir, "scratch");
  await mkdir(scratch, { recursive: true });
  return {
    cwd: host.cwd,
    profile: host.profile,
    sessionId: manifest.sessionId,
    dir,
    scratch,
    manifest,
    signal,
    sandboxes: await host.sandboxes(),
  };
}

/** Taking a land back gets its own time: it must work although that of the landing is up. */
const takenBack = (ctx: LandContext, journal: Journal) =>
  undo({ ...ctx, signal: AbortSignal.timeout(UNDO_MS) }, journal);

/** A land the last process left open: finished when the chat had arrived, otherwise taken back. */
async function recover(
  host: LandHost,
  id: string,
  receipt: Receipt,
  signal: AbortSignal,
): Promise<Receipt> {
  if (!receipt.pending) return receipt;
  const { manifest, journal } = receipt.pending;
  const mark = await readMark(journal.cwd, manifest.sessionId).catch(() => undefined);
  let next: Receipt = {};
  if (mark?.state === "arrived" && mark.id === id) {
    next = { landed: landedOf(id, manifest.sessionId, journal) };
  } else {
    await takenBack(await context(host, manifest, signal), journal);
  }
  await writeReceipt(host.cwd, id, next);
  return next;
}

/** Moves the unpacked session folders into place, the chat itself last. */
async function arriveChat(host: LandHost, ctx: LandContext, journal: Journal): Promise<void> {
  const { sessionId, manifest, signal } = ctx;
  const { cwd, branch } = journal;
  const sent = manifest.git?.branch ?? null;
  const staging = join(projectPaths(cwd).flecten, "moves", `${manifest.id}.staging`);
  try {
    const folders = await unpackChatBundle(
      join(ctx.dir, "chat.bundle"),
      staging,
      ctx.scratch,
      cwd,
      sessionId,
      signal,
    );
    const mark: Mark = {
      id: manifest.id,
      state: "arrived",
      peer: { location: null, name: manifest.from.name, cwd: manifest.from.cwd },
      at: new Date().toISOString(),
      left: null,
      submodules: manifest.git?.submodules ?? false,
      ...(branch && branch !== sent ? { renamed: { from: sent, to: branch } } : {}),
    };
    await atomicWrite(
      join(staging, "sessions", sessionId, MARK_FILE),
      `${JSON.stringify(mark)}\n`,
      0o600,
    );
    if (cwd === host.cwd && existsSync(sessionPaths(cwd, sessionId).session))
      await host.deleteSession(sessionId);
    await mkdir(join(projectPaths(cwd).flecten, "sessions"), { recursive: true });
    for (const id of [...folders.filter((id) => id !== sessionId), sessionId]) {
      const target = sessionPaths(cwd, id).session;
      if (existsSync(target)) {
        // The Worker of the old copy goes to the trash; anything else there is not this chat's.
        if (id !== `${sessionId}_worker`) continue;
        const trash = join(projectPaths(cwd).flecten, "trash");
        await mkdir(trash, { recursive: true });
        await rename(target, join(trash, `${id}-${Date.now().toString(36)}`));
      }
      await rename(join(staging, "sessions", id), target);
    }
  } finally {
    await rm(staging, { recursive: true, force: true });
  }
}

async function verifyPackage(ctx: LandContext): Promise<void> {
  const { manifest, dir, signal } = ctx;
  const expected = manifest.git ? ["chat.bundle", "code.bundle"] : ["chat.bundle"];
  if (manifest.files.map((file) => file.name).join() !== expected.join())
    throw new MoveError("failed", "The package does not match its description.");
  for (const file of manifest.files) {
    const found = await describeFile(dir, file.name, signal);
    if (found.bytes !== file.bytes || found.sha256 !== file.sha256)
      throw new MoveError("failed", `${file.name} arrived damaged.`);
  }
}

export function landPackage(
  host: LandHost,
  manifest: MoveManifest,
  signal: AbortSignal,
  /** Between the files and the chat: where a test cuts the process off. */
  beforeChat?: () => void,
): Promise<MoveLanded> {
  const { id, sessionId } = manifest;
  return serialized(`move:${host.cwd}`, async () => {
    const receipt = await recover(host, id, await readReceipt(host.cwd, id), signal);
    if (receipt.landed) return receipt.landed;
    if (receipt.closed) throw new MoveError("closed", "This move was taken back.");
    const ctx = await context(host, manifest, signal);
    await verifyPackage(ctx);
    const mark = await readMark(host.cwd, sessionId);
    if (existsSync(sessionPaths(host.cwd, sessionId).events) && mark?.state !== "left")
      throw new MoveError("closed", "This computer already has a live copy of the chat.");
    try {
      const planned = await plan(ctx, mark);
      const { journal } = planned;
      const save = () => writeReceipt(host.cwd, id, { pending: { manifest, journal } });
      await save();
      const takeBack = async (error: unknown): Promise<never> => {
        await takenBack(ctx, journal);
        await writeReceipt(host.cwd, id, {});
        throw error;
      };
      await apply(ctx, planned).then(save).catch(takeBack);
      beforeChat?.();
      const elsewhere = journal.cwd !== host.cwd;
      const arrive = async () => {
        if (elsewhere) {
          await mkdir(journal.cwd, { recursive: true });
          await rememberFolder(host.profile, journal.cwd);
        }
        await arriveChat(host, ctx, journal);
      };
      await arrive().catch(takeBack);
      // The repository around a moved subproject was made to hold it, not to be listed.
      if (elsewhere && !journal.made) removeProject(host.profile, host.cwd);
      // A sandbox the chat had before it left must not claim it again.
      let bound = await ctx.sandboxes.forSession(sessionId);
      while (bound && bound.path !== journal.folder) {
        await ctx.sandboxes.release(sessionId);
        bound = await ctx.sandboxes.forSession(sessionId);
      }
      const landed = landedOf(id, sessionId, journal);
      await writeReceipt(host.cwd, id, { landed });
      return landed;
    } finally {
      const repo = await findRepo(host.cwd, AbortSignal.timeout(30_000));
      if (repo) await dropRefs(repo, id);
      await rm(ctx.scratch, { recursive: true, force: true });
    }
  });
}

/** Whether the chat of a move arrived here. With `close` a move that did not never will. */
export function landedMove(
  host: LandHost,
  id: string,
  close: boolean,
  signal: AbortSignal,
): Promise<MoveLanded | null> {
  return serialized(`move:${host.cwd}`, async () => {
    const receipt = await recover(host, id, await readReceipt(host.cwd, id), signal);
    if (receipt.landed) return receipt.landed;
    if (close) await writeReceipt(host.cwd, id, { closed: true });
    return null;
  });
}
