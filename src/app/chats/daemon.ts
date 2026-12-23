import { randomBytes } from "node:crypto";
import { z } from "zod";
import { readDaemonRecord } from "../../../shared/daemon-protocol.cjs";
import { productEnv } from "../../../shared/environment.cjs";
import {
  type LedEntry,
  LedEntrySchema,
  type LedRequest,
  makesSandbox,
} from "../../computers/led-wire";
import { DaemonClient } from "../../daemon/client";
import { movesDir } from "../../move/folder";
import { SANDBOX_WAIT_MS } from "../../sandbox/setup";

const CALL_MS = 2 * 60_000;
/** A package of code on a slow line. */
export const LONG_MS = 12 * 60_000;
/** A command that waits for a sandbox there: two hops above the runtime that sets it up. */
export const LED_SANDBOX_MS = SANDBOX_WAIT_MS + 2 * 60_000;

function daemonRecord() {
  const profile = productEnv("PROFILE")?.trim();
  return profile ? readDaemonRecord(profile) : null;
}

export const hasDaemon = () => daemonRecord() !== null;

export const newPackageId = () => `mv_${randomBytes(8).toString("hex")}`;

export function packageDir(id: string): string {
  const profile = productEnv("PROFILE")?.trim();
  if (!profile) throw new Error("This runtime has no profile folder.");
  return movesDir(profile, id);
}

export async function askDaemon(
  request: LedRequest,
  signal: AbortSignal = new AbortController().signal,
  timeoutMs = CALL_MS,
): Promise<unknown> {
  const record = daemonRecord();
  if (!record)
    throw new Error(
      "Other computers need the Flecten daemon, and none is running for this folder.",
    );
  const limit = AbortSignal.any([signal, AbortSignal.timeout(timeoutMs)]);
  return new DaemonClient(record).call("POST", "/v1/computers/led", request, limit);
}

const Reply = z.object({ reply: z.record(z.string(), z.unknown()) });

/** A command of the runtime of a folder on another computer. */
export async function relay(
  computer: string,
  cwd: string,
  command: Extract<LedRequest, { op: "command" }>["command"],
  signal: AbortSignal,
) {
  const request = { op: "command" as const, computer, cwd, command };
  const limit = makesSandbox(command) ? LED_SANDBOX_MS : LONG_MS;
  return Reply.parse(await askDaemon(request, signal, limit)).reply;
}

const Entries = z.object({
  entries: z.array(LedEntrySchema.extend({ online: z.boolean() })),
});
export type AwayEntry = LedEntry & { online: boolean };

/** The chats this folder leads on other computers; none without a daemon. */
export async function awayEntries(cwd: string, signal?: AbortSignal): Promise<AwayEntry[]> {
  if (!hasDaemon()) return [];
  return Entries.parse(await askDaemon({ op: "entries", leaderCwd: cwd }, signal)).entries;
}
