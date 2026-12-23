import { z } from "zod";
import type { ComputerActivity } from "../../../shared/computers";
import type { RemotePushPayload } from "../../../shared/remote";
import { SessionStateSchema } from "../../../shared/session-state";
import type { Connection } from "../../computers/connection";
import type { WorkspaceRegistry } from "../workspaces";
import type { Approvals } from "./approvals";

/** After a longer outage, what finished meanwhile is no longer news. */
const STALE_MS = 120_000;
const LOOK_MS = 20_000;
const Summary = z.object({
  title: z.string().optional(),
  lastPrompt: z.string().optional(),
  startedBy: z.unknown().optional(),
  origin: z.string().optional(),
});

export type Watched = Pick<Connection, "saved" | "status" | "activity" | "projects" | "peerEpoch">;
type Kind = "approval" | "question" | "done";

interface Seen {
  activity?: ComputerActivity[];
  epoch?: string;
  chats?: Map<string, ComputerActivity>;
  downAt?: number | undefined;
  /** Notices whose chat the folder list does not show yet, so what kind of chat it is is unknown. */
  unlisted: Map<string, { chat: ComputerActivity; kind: Kind; since: number }>;
}

const keyOf = (chat: ComputerActivity) => JSON.stringify([chat.cwd, chat.sessionId]);

/** Turns what the added computers say they are doing into notifications. */
export class AwayChats {
  readonly #seen = new Map<string, Seen>();

  constructor(
    private readonly approvals: Approvals,
    private readonly push: (payload: RemotePushPayload) => void,
    private readonly now: () => number = Date.now,
  ) {}

  /** Called on every change, synchronously: `activity` is a new list whenever it was reported. */
  check(connections: Iterable<Watched>, registry: WorkspaceRegistry) {
    const present = new Set<string>();
    for (const connection of connections) {
      const { id } = connection.saved;
      present.add(id);
      const seen: Seen = this.#seen.get(id) ?? { unlisted: new Map() };
      this.#seen.set(id, seen);
      const { activity, peerEpoch } = connection;
      if (connection.status !== "online") {
        // What a lost link leaves behind says nothing about the chats.
        seen.activity = activity;
        if (seen.chats) seen.downAt ??= this.now();
        continue;
      }
      if (activity !== seen.activity) this.#compare(seen, activity, peerEpoch);
      this.#decide(connection, seen, registry);
    }
    for (const id of this.#seen.keys()) if (!present.has(id)) this.#seen.delete(id);
  }

  #compare(seen: Seen, activity: ComputerActivity[], peerEpoch: string) {
    // A restarted daemon knows nothing of before: it counts as a first sight.
    const before = seen.epoch === peerEpoch ? seen.chats : undefined;
    const late = seen.downAt !== undefined && this.now() - seen.downAt > STALE_MS;
    const now = new Map(activity.map((chat) => [keyOf(chat), chat]));
    Object.assign(seen, { activity, epoch: peerEpoch, chats: now, downAt: undefined });
    if (!before) return seen.unlisted.clear();
    const tell = (chat: ComputerActivity, kind: Kind) =>
      seen.unlisted.set(`${keyOf(chat)} ${kind}`, { chat, kind, since: this.now() });
    for (const [key, chat] of now) {
      const was = before.get(key);
      if (chat.approvals > (was?.approvals ?? 0)) tell(chat, "approval");
      else if (chat.questions > (was?.questions ?? 0)) tell(chat, "question");
    }
    if (late) return;
    for (const [key, was] of before) if (was.running && !now.get(key)?.running) tell(was, "done");
  }

  /** Sends what the list can already judge; the rest waits for the next list. */
  #decide(connection: Watched, seen: Seen, registry: WorkspaceRegistry) {
    for (const [key, { chat, kind, since }] of seen.unlisted) {
      const open = seen.chats?.get(keyOf(chat));
      // A wait lasts while it is open; a finished run is news for two minutes only.
      const over =
        kind === "done"
          ? this.now() - since > STALE_MS
          : !(kind === "approval" ? open?.approvals : open?.questions);
      if (over) {
        seen.unlisted.delete(key);
        continue;
      }
      // Only folders that computer lists can be opened from the phone.
      const folder = connection.projects.find((project) => project.path === chat.cwd);
      const listed = folder?.sessions.find((session) => session.id === chat.sessionId);
      if (!folder || !listed) continue;
      seen.unlisted.delete(key);
      const summary = Summary.safeParse(listed).data;
      if (!summary || silent(kind, summary)) continue;
      void this.#tell(connection, folder, summary, chat, kind, registry).catch(() => undefined);
    }
  }

  async #tell(
    connection: Watched,
    folder: Watched["projects"][number],
    summary: z.infer<typeof Summary>,
    chat: ComputerActivity,
    kind: Kind,
    registry: WorkspaceRegistry,
  ) {
    const { cwd, sessionId } = chat;
    const computer = connection.saved.id;
    const projectless = folder.projectRoot === null;
    // The counts say nothing of how a run ended or what is asked, so the chat's state does.
    const state =
      kind === "question" ? undefined : await look(registry, computer, projectless, chat);
    if (kind === "done" && (state?.running || state?.phase === "stopped")) return;
    const asked = kind === "approval" ? state?.approvals.at(-1) : undefined;
    const approval =
      asked && this.approvals.offer(asked, { computer, cwd, projectless, sessionId });
    const where = projectless ? "Chat" : folder.name;
    this.push({
      kind: kind === "done" && state?.phase === "failed" ? "failed" : kind,
      chat: (summary.title || summary.lastPrompt || "Flecten").slice(0, 120),
      project: `${where}, ${connection.saved.name}`.slice(0, 120),
      url: `/?project=${encodeURIComponent(cwd)}&session=${encodeURIComponent(sessionId)}&computer=${computer}`,
      ...(approval ? { approval } : {}),
    });
  }
}

/**
 * The rule of `Notifications` for local chats, read from the summary: a task of a line asks the
 * person through its line, and a chat another chat runs reports to that one except for approvals.
 * Workers have no activity of their own. A summary does not tell a twin's run.
 */
function silent(kind: Kind, { startedBy, origin }: z.infer<typeof Summary>) {
  return kind === "approval" ? origin === "lines" : startedBy !== undefined;
}

/** The chat's state over there; nothing when it cannot be asked, and the notice goes without it. */
async function look(
  registry: WorkspaceRegistry,
  location: string,
  projectless: boolean,
  { cwd, sessionId }: ComputerActivity,
) {
  try {
    const workspace = registry.open({ cwd, projectless, location });
    const line = await workspace.request({ type: "status", sessionId }, LOOK_MS);
    return SessionStateSchema.safeParse((JSON.parse(line) as { state?: unknown }).state).data;
  } catch {
    return undefined;
  }
}
