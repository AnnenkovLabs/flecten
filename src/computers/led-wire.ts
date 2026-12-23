import { z } from "zod";
import { MoveFileSchema, MoveIdSchema } from "../../shared/moves";
import { isObject } from "../util/json";

// What a runtime asks its daemon to lead chats on other computers: `POST /v1/computers/led`.

const Id = z.string().min(1).max(200);
const Path = z.string().min(1).max(4096);
const Computer = z.string().min(1).max(64);

/** A chat on another computer and who leads it, as `<profile>/computers/led.json` keeps it. */
export const LedEntrySchema = z.object({
  computer: Computer,
  computerName: z.string().max(80),
  /** Folder of the chat there. */
  cwd: Path,
  chat: Id,
  title: z.string().max(200),
  model: z.string().max(400),
  leader: Id,
  leaderCwd: Path,
  projectless: z.boolean(),
  /** The commit of the code that travelled there; null when the chat got none from here. */
  base: z.string().max(64).nullable(),
  /** The last state heard from there. */
  state: z.string().max(32),
  /** Not delivered yet because the computer was away. */
  end: z.enum(["stop", "drop"]).optional(),
  /** The package id a folder was made there with, so a failed start takes it away again. */
  made: MoveIdSchema.optional(),
  /** The chat was there at least once, so its absence means it was deleted. */
  seen: z.boolean().optional(),
});
export type LedEntry = z.infer<typeof LedEntrySchema>;

/** Commands of a runtime over there that a runtime here may send through the daemon. */
const Relayed = z.looseObject({
  type: z.enum(["chat.move.known", "chats.led", "code.land", "code.pack"]),
});

/** Whether a relayed command may have to wait for a new sandbox to be set up there. */
export const makesSandbox = (command: Record<string, unknown>) =>
  command.type === "code.land" ||
  (command.type === "chats.led" && isObject(command.args) && command.args.operation === "start");

export const LedRequestSchema = z.discriminatedUnion("op", [
  z.object({ op: z.literal("computers"), leaderCwd: Path }),
  z.object({ op: z.literal("command"), computer: Computer, cwd: Path, command: Relayed }),
  z.object({
    op: z.literal("folder"),
    computer: Computer,
    id: MoveIdSchema,
    leaderCwd: Path,
  }),
  z.object({
    op: z.literal("transfer"),
    computer: Computer,
    id: MoveIdSchema,
    direction: z.enum(["send", "fetch"]),
    file: MoveFileSchema,
  }),
  /** Removes a package on both computers. */
  z.object({ op: z.literal("clean"), computer: Computer, id: MoveIdSchema }),
  z.object({ op: z.literal("record"), entry: LedEntrySchema }),
  z.object({ op: z.literal("entries"), leaderCwd: Path }),
  /** Stops chats there, or removes them; remembered while their computer is away. */
  z.object({ op: z.literal("end"), chats: z.array(Id).max(200), drop: z.boolean() }),
  /** The leading chat was deleted here. */
  z.object({ op: z.literal("forget"), leader: Id }),
]);
export type LedRequest = z.infer<typeof LedRequestSchema>;

export const LedComputerSchema = z.object({
  id: Computer,
  name: z.string(),
  online: z.boolean(),
  /** Its Flecten knows how to lead chats. */
  able: z.boolean(),
  freeCores: z.number().nullable(),
  running: z.number().nullable(),
  models: z.array(z.string()).nullable(),
  projects: z.array(
    z.object({ path: z.string(), repository: z.string().nullable(), trusted: z.boolean() }),
  ),
  /** The folder an earlier start made there for this project. */
  made: z.string().nullable(),
});
export type LedComputer = z.infer<typeof LedComputerSchema>;

export const LedComputersSchema = z.object({
  self: z.object({ name: z.string(), freeCores: z.number().nullable(), running: z.number() }),
  computers: z.array(LedComputerSchema),
});
