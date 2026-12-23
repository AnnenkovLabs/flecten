import { z } from "zod";
import { ComputerIdSchema } from "./server";

// Contract of moving a chat, its files and its history to another computer. The runtime that has the
// chat packs it, the daemon of this computer carries the package, the runtime over there unpacks it.
// At any moment exactly one copy of the chat can take a turn.

export const MoveIdSchema = z.string().regex(/^mv_[0-9a-f]{16}$/);
const Commit = z.string().regex(/^([0-9a-f]{40}|[0-9a-f]{64})$/);
const Bytes = z.number().int().nonnegative();

/** Why a chat cannot move, for the UI to translate. Nothing has changed on either computer. */
export const MoveErrorCodeSchema = z.enum([
  /** A run, an approval, a question, a subagent or a background command is still open. */
  "busy",
  /** A Lines chat or a chat that already moved away. */
  "fixed",
  /** `git` is missing on one of the two computers. */
  "no_git",
  /** A merge, rebase, cherry-pick or unresolved conflict is under way. */
  "merge",
  /** A submodule has changes or commits that exist only here. */
  "submodule",
  /** Changed files are kept by Git LFS and their content is only here. */
  "lfs",
  /** The folder without Git holds links, special files or too many files. */
  "folder",
  "too_large",
  /** Not enough free space on the other computer. */
  "no_space",
  /** Files changed while they were being packed. */
  "changed",
  "offline",
  /** Flecten there is too old for this. */
  "outdated",
  /** The other computer already refused or took back this move. */
  "closed",
  "failed",
]);

/** What the person should know before moving. Read only. */
export const MoveLookSchema = z.object({
  /** Reasons that stop the move, empty when it can start. */
  problems: z.array(MoveErrorCodeSchema),
  title: z.string(),
  /** Null for a folder without Git. */
  branch: z.string().nullable(),
  /** Files with uncommitted changes, new files included. */
  changed: Bytes,
  /** `host/owner/name` of origin, or null. */
  repository: z.string().nullable(),
  /** Ignored files the project lists in `.worktreeinclude`, such as `.env`: they travel only on request. */
  ignored: z.array(z.string()).max(200),
  /** Messages waiting in the queue travel along. */
  queued: Bytes,
  model: z.string().nullable(),
});

/** One file of a package. Both are git bundles, so git itself checks every object on arrival. */
export const MoveFileSchema = z.object({
  name: z.enum(["chat.bundle", "code.bundle"]),
  bytes: Bytes,
  sha256: z.string().length(64),
});

export const MoveManifestSchema = z.object({
  version: z.literal(1),
  id: MoveIdSchema,
  sessionId: z.string().min(1),
  title: z.string(),
  from: z.object({ name: z.string(), cwd: z.string() }),
  files: z.array(MoveFileSchema).min(1).max(2),
  git: z
    .object({
      branch: z.string().nullable(),
      /** Commit the checkout is on. */
      tip: Commit,
      /** Commit on top of `tip` with the working tree as it was, new files included. */
      work: Commit,
      /** Tree of the staging area. */
      index: Commit,
      origin: z.string().nullable(),
      /** The project is a folder inside the repository, "" for its top. */
      prefix: z.string(),
      submodules: z.boolean(),
    })
    .nullable(),
});

/** Answer of the computer that received the chat; the same for every repeat of the same move. */
export const MoveLandedSchema = z.object({
  id: MoveIdSchema,
  sessionId: z.string(),
  cwd: z.string(),
  /** Folder the chat works in: `cwd`, its old folder there, or a separate working copy. */
  folder: z.string(),
  branch: z.string().nullable(),
  /** `returned`: into the unchanged folder it once left. */
  place: z.enum(["returned", "sandbox", "folder"]),
  at: z.string(),
});

/** Kept as `move.json` in the folder of the session. Absent for a chat that never moved. */
export const MoveMarkSchema = z.object({
  id: MoveIdSchema,
  /** `leaving` and `left` chats take no turns here. */
  state: z.enum(["leaving", "left", "arrived"]),
  /** The other computer as this one knows it; null when that is the computer of the daemon itself. */
  peer: z.object({ location: ComputerIdSchema.nullable(), name: z.string(), cwd: z.string() }),
  at: z.string(),
  /** The state of the folder when the chat left it, so that it can return into the same folder. */
  left: z.object({ folder: z.string(), tip: Commit, tree: Commit }).nullable(),
});

export const MovePhaseSchema = z.enum(["packing", "sending", "landing", "finishing"]);

const Place = z.object({ location: ComputerIdSchema.nullable(), name: z.string() });
/** A move as the daemon tells it to every window. */
export const MoveSchema = z.object({
  id: MoveIdSchema,
  sessionId: z.string(),
  title: z.string(),
  from: Place.extend({ cwd: z.string() }),
  /** `cwd` is null until a new folder was made for it. */
  to: Place.extend({ cwd: z.string().nullable() }),
  /** `unknown`: the other computer went away before it said whether the chat arrived. */
  state: z.enum(["moving", "unknown", "done", "failed"]),
  phase: MovePhaseSchema,
  bytes: Bytes,
  total: Bytes,
  error: MoveErrorCodeSchema.nullable(),
  /** What git or the system said, for the details. */
  detail: z.string().nullable(),
  startedAt: z.string(),
  landed: MoveLandedSchema.nullable(),
});

export type MoveErrorCode = z.infer<typeof MoveErrorCodeSchema>;
export type MoveLook = z.infer<typeof MoveLookSchema>;
export type MoveFile = z.infer<typeof MoveFileSchema>;
export type MoveManifest = z.infer<typeof MoveManifestSchema>;
export type MoveLanded = z.infer<typeof MoveLandedSchema>;
export type MoveMark = z.infer<typeof MoveMarkSchema>;
export type Move = z.infer<typeof MoveSchema>;
