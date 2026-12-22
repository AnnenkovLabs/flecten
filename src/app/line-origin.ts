import { join } from "node:path";
import { z } from "zod";
import { productEnv } from "../../shared/environment.cjs";
import {
  LINES_HOME_DIR,
  LinesContextSchema,
  LinesLineSchema,
  LinesMessageOriginSchema,
  LinesTaskSchema,
} from "../../shared/lines";
import type { Event } from "../core/types";
import { Files } from "../lines/files";

/** Session id to line id, for the tasks the lines of this profile started in `project`. */
function taskOwners(project: string) {
  const owners = new Map<string, string>();
  const profile = productEnv("PROFILE")?.trim();
  if (!profile) return owners;
  const home = new Files(join(profile, LINES_HOME_DIR));
  for (const line of home.read("lines.json", LinesLineSchema.array(), [])) {
    const tasks = home.read(join(line.id, "tasks.json"), LinesTaskSchema.array(), []);
    for (const task of tasks) if (task.project === project) owners.set(task.sessionId, line.id);
  }
  return owners;
}

export function taskOrigins<T extends { id: string }>(project: string, sessions: T[]) {
  if (!sessions.length) return sessions;
  const owners = taskOwners(project);
  return sessions.map((session) =>
    owners.has(session.id)
      ? { ...session, origin: "lines" as const, lineId: owners.get(session.id) }
      : session,
  );
}

const Mode = z.enum(["sprint", "standard", "deep"]);
const pending = new Map<string, z.infer<typeof Mode>>();
/** Sessions a line started here. A linked server's tasks are known only from their `run`. */
const started = new Set<string>();
export function delegateSession(id: string, mode: unknown) {
  pending.set(id, Mode.default("standard").parse(mode));
  started.add(id);
}

let lastRead = { at: 0, project: "", owners: new Map<string, string>() };
/** True for a task of a line, also after a restart: the line's own task list says so. */
export function isLinesSession(project: string, id: string | undefined) {
  if (id === undefined) return false;
  if (started.has(id)) return true;
  // The list is read at most once a second: every tool call of every session asks.
  if (lastRead.project !== project || Date.now() - lastRead.at > 1000)
    lastRead = { at: Date.now(), project, owners: taskOwners(project) };
  return lastRead.owners.has(id);
}
export function markDelegation(event: Event) {
  if (event.type !== "session.started") return;
  const mode = pending.get(event.sessionId);
  if (!mode) return;
  pending.delete(event.sessionId);
  Object.assign(event, { origin: "lines", mode });
  return mode;
}

const metadata = z.object({
  context: LinesContextSchema.array().optional(),
  origin: LinesMessageOriginSchema.or(z.literal("lines")).optional(),
  channel: z.string().optional(),
  messageId: z.string().optional(),
  private: z.boolean().optional(),
  mode: Mode.optional(),
});
export function originFields(event: Event) {
  return ["session.started", "steer.applied", "message.finished"].includes(event.type)
    ? metadata.parse(event)
    : {};
}
