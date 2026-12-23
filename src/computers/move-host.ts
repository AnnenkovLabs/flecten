import { z } from "zod";
import { MoveErrorCodeSchema } from "../../shared/moves";
import { MoveError } from "../move/error";
import { abortable } from "../util/abort";
import type { Connection } from "./connection";
import { hasSpace, makeFolder, removeFolder, removePackage } from "./move-peer";
import type { Journal } from "./move-store";

export const ASK_MS = 2 * 60_000;
const PEER_MS = 60_000;

export type End = "from" | "to";

/** What a move needs from the daemon around it. */
export interface MoveHost {
  profile: string;
  stop: AbortSignal;
  connection(location: string): Connection | undefined;
  /** A command of the runtime of a folder, here (null) or on an added computer. */
  request(
    location: string | null,
    folder: { cwd: string; projectless: boolean },
    command: Record<string, unknown> & { type: string },
    timeoutMs: number,
  ): Promise<string>;
  save(journal: Journal): Promise<void>;
  changed(): void;
  refresh(): void;
}

const Reply = z.looseObject({
  ok: z.boolean(),
  error: z.string().optional(),
  code: z.string().optional(),
});
const Made = z.object({ cwd: z.string().min(1) });
const Space = z.object({ ok: z.boolean() });

export function connectionOf(host: MoveHost, location: string) {
  const connection = host.connection(location);
  if (!connection) throw new MoveError("offline", "The computer is no longer in the list.");
  return connection;
}

/** The reply of a runtime. A `MoveError` is final: nothing is left to find out. */
export async function ask(
  host: Pick<MoveHost, "connection" | "request">,
  location: string | null,
  folder: { cwd: string; projectless: boolean },
  command: Record<string, unknown> & { type: string },
  timeoutMs: number,
  signal: AbortSignal,
) {
  // A computer that goes away must not leave the move waiting out the whole time limit.
  const down = new AbortController();
  const connection = location === null ? undefined : host.connection(location);
  const unsubscribe = connection?.onDown(() => down.abort(new Error("The computer is offline.")));
  try {
    const work = host.request(location, folder, command, timeoutMs);
    const text = await abortable(work, AbortSignal.any([signal, down.signal]));
    const reply = Reply.parse(JSON.parse(text));
    if (reply.ok) return reply;
    const code = MoveErrorCodeSchema.safeParse(reply.code);
    const message = reply.error ?? "The command failed.";
    throw code.success ? new MoveError(code.data, message) : new Error(message);
  } finally {
    unsubscribe?.();
  }
}

/** `POST /api/computer/moves/<id><path>` and the like on an added computer. */
async function peer(
  host: MoveHost,
  location: string,
  method: string,
  path: string,
  body: unknown,
  signal: AbortSignal,
): Promise<unknown> {
  const response = await connectionOf(host, location).call(method, `/api/computer/moves/${path}`, {
    signal: AbortSignal.any([signal, AbortSignal.timeout(PEER_MS)]),
    ...(body === undefined
      ? {}
      : { headers: { "content-type": "application/json" }, body: JSON.stringify(body) }),
  });
  if (!response.ok) throw new Error(`The computer answered ${response.status}.`);
  return response.json();
}

/** Makes the folder for a chat that has none at the target. */
export async function makeTarget(host: MoveHost, journal: Journal, signal: AbortSignal) {
  const { id, from, to } = journal;
  if (to.location !== null) {
    const body = { name: from.cwd };
    return Made.parse(await peer(host, to.location, "POST", `${id}/folder`, body, signal)).cwd;
  }
  return makeFolder(host.profile, id, from.cwd).catch((error: unknown) => {
    if ((error as NodeJS.ErrnoException).code !== "ENOENT") throw error;
    throw new MoveError("no_git", "git is missing on this computer.");
  });
}

export async function roomThere(host: MoveHost, journal: Journal, signal: AbortSignal) {
  const { id, to, total } = journal;
  if (to.location === null) return hasSpace(host.profile, total);
  return Space.parse(await peer(host, to.location, "POST", id, { bytes: total }, signal)).ok;
}

/** The package of one side and, after a failure, the folder made for the move. Best effort. */
export async function removeSide(host: MoveHost, journal: Journal, end: End, failed: boolean) {
  const { id, newFolder } = journal;
  const { location } = journal[end];
  const folder = failed && newFolder && end === "to";
  try {
    if (location === null) {
      await removePackage(host.profile, id);
      if (folder) await removeFolder(host.profile, id);
    } else if (host.connection(location)?.status === "online") {
      const path = folder ? `${id}?failed=1` : id;
      await peer(host, location, "DELETE", path, undefined, host.stop);
    }
  } catch {
    // Packages without a journal are removed a day later.
  }
}
