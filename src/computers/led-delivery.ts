import { createHash, randomUUID } from "node:crypto";
import { hostname } from "node:os";
import { z } from "zod";
import awayNotice from "../../prompts/chats/away.md" with { type: "text" };
import removedNotice from "../../prompts/chats/removed.md" with { type: "text" };
import { LedNewsSchema } from "../../shared/chats";
import type { ComputerLoad } from "../../shared/computers";
import type { WorkspaceRegistry } from "../daemon/workspaces";
import { SANDBOX_WAIT_MS } from "../sandbox/setup";
import { markdownValue } from "../util/markdown";
import { Mutex } from "../util/mutex";
import { redact } from "../util/redact";
import type { Connection } from "./connection";
import type { LedStore } from "./led-store";
import { type LedEntry, makesSandbox } from "./led-wire";
import { ask } from "./move-host";

const COMMAND_MS = 11 * 60_000;
const PEER_MS = 60_000;
const WAKE_MS = 60_000;
const RUN_ENDS: ReadonlySet<unknown> = new Set([
  "session.finished",
  "session.state",
  "job.finished",
]);
const Woken = z.object({ accepted: z.boolean() });

export interface LedOptions {
  profile: string;
  registry(): WorkspaceRegistry;
  connection(id: string): Connection | undefined;
  connections(): Iterable<Connection>;
  running(): number;
  load(): ComputerLoad | null;
  log(line: string): void;
}

const thisComputer = () => hostname().slice(0, 80) || "Computer";

/**
 * What goes between this computer and the ones with led chats: commands there, and here the wake of
 * a leader when a computer tells something new. Nothing is polled.
 */
export class LedDelivery {
  /** What each computer looked like when it was last asked. */
  readonly #seen = new Map<string, string>();
  readonly #queues = new Map<string, Mutex>();
  readonly #queued = new Set<string>();
  /** Leaders that were busy, and the computer whose news waits for them. */
  readonly #waiting = new Map<string, string>();
  readonly #tasks = new Set<Promise<unknown>>();
  readonly #host;

  constructor(
    private readonly options: LedOptions,
    private readonly store: LedStore,
    private readonly signal: AbortSignal,
  ) {
    this.#host = {
      connection: options.connection,
      request: (
        location: string | null,
        folder: { cwd: string; projectless: boolean },
        command: Record<string, unknown> & { type: string },
        timeoutMs: number,
      ) =>
        options
          .registry()
          .open({ ...folder, ...(location === null ? {} : { location }) })
          .request({ ...command, requestId: randomUUID() }, timeoutMs),
    };
  }

  async settled() {
    await Promise.allSettled(this.#tasks);
  }

  /** Something about some computer changed: the ones that look different are asked for news. */
  changed() {
    for (const id of new Set(this.store.chats.map((entry) => entry.computer))) {
      const connection = this.options.connection(id);
      const now = connection
        ? `${connection.status}:${connection.revision}:${connection.activityRevision}`
        : "gone";
      if (this.#seen.get(id) === now) continue;
      this.#seen.set(id, now);
      this.#schedule(id);
    }
  }

  /** A run of a leader here ended, so news that found it busy is offered again. */
  observe(message: Record<string, unknown>) {
    const { type, sessionId } = message;
    if (!RUN_ENDS.has(type) || typeof sessionId !== "string") return;
    const computer = this.#waiting.get(sessionId);
    if (computer) this.#schedule(computer);
  }

  /** The leading chat is gone: nothing waits for it. */
  forget(leader: string) {
    this.#waiting.delete(leader);
  }

  online(id: string) {
    const connection = this.options.connection(id);
    if (connection?.status !== "online") throw new Error("The computer is offline.");
    return connection;
  }

  async command(
    computer: string,
    cwd: string,
    command: Record<string, unknown> & { type: string },
    signal: AbortSignal,
  ) {
    this.online(computer);
    const folder = { cwd, projectless: false };
    const limit = makesSandbox(command) ? SANDBOX_WAIT_MS + 60_000 : COMMAND_MS;
    return ask(this.#host, computer, folder, command, limit, signal);
  }

  /** The move routes of another computer, which also take the code of led chats. */
  async peer(id: string, method: string, path: string, body: unknown, signal: AbortSignal) {
    const response = await this.online(id).call(method, `/api/computer/moves/${path}`, {
      signal: AbortSignal.any([signal, AbortSignal.timeout(PEER_MS)]),
      ...(body === undefined
        ? {}
        : { headers: { "content-type": "application/json" }, body: JSON.stringify(body) }),
    });
    if (!response.ok) throw new Error(`The computer answered ${response.status}.`);
    return response.json();
  }

  /** Asks again although nothing seems to have changed: the leader is looking at its chats. */
  refresh(computer: string) {
    this.#schedule(computer);
  }

  #schedule(computer: string) {
    // A run that has not started yet sees the newest state anyway.
    if (this.#queued.has(computer) || this.signal.aborted) return;
    void this.run(computer);
  }

  /** One delivery at a time for each computer. */
  run(computer: string): Promise<void> {
    let queue = this.#queues.get(computer);
    if (!queue) {
      queue = new Mutex();
      this.#queues.set(computer, queue);
    }
    this.#queued.add(computer);
    const task = queue
      .run(() => {
        this.#queued.delete(computer);
        return this.#deliver(computer);
      }, this.signal)
      .catch((error: unknown) => this.#report(computer, error))
      .finally(() => this.#tasks.delete(task));
    this.#tasks.add(task);
    return task;
  }

  #report(computer: string, error: unknown) {
    if (!this.signal.aborted) this.options.log(`led: ${computer}: ${redact(String(error))}`);
  }

  /** Nobody waits for this write: a failed one is logged and the delivery goes on. */
  #kept(computer: string, write: Promise<void>) {
    return write.catch((error: unknown) => this.#report(computer, error));
  }

  /** One that fails is tried again at the next change and holds back none of the others. */
  async #each(computer: string, entries: LedEntry[], task: (entry: LedEntry) => Promise<void>) {
    for (const entry of entries)
      await task(entry).catch((error: unknown) => this.#report(computer, error));
  }

  async #deliver(computer: string) {
    const of = () => this.store.chats.filter((entry) => entry.computer === computer);
    const connection = this.options.connection(computer);
    if (!connection) return this.#removed(of());
    if (connection.status !== "online") return;
    await this.#each(
      computer,
      of().filter((entry) => entry.end),
      (entry) => this.#end(entry),
    );
    const groups = new Map(
      of()
        .filter((entry) => !entry.end)
        .map((entry) => [`${entry.leader}\n${entry.cwd}`, entry]),
    );
    await this.#each(computer, [...groups.values()], (entry) => this.#news(entry));
  }

  /** A stop, or the removal of a chat whose start failed, that was not there yet. */
  async #end(entry: LedEntry) {
    const { computer, chat, made, base } = entry;
    const drop = entry.end === "drop";
    const command = {
      type: "chats.led",
      leader: { id: entry.leader, title: "", computer: thisComputer() },
      args: { operation: "stop", id: chat },
      drop,
      ...(drop && made && base ? { unland: base } : {}),
    };
    await this.command(computer, entry.cwd, command, this.signal);
    if (!drop) {
      // A drop asked for meanwhile stays.
      if (this.store.chats.find((known) => known.chat === chat)?.end === "stop")
        await this.#kept(computer, this.store.patch(chat, { end: undefined }));
      return;
    }
    if (made) {
      const registry = this.options.registry();
      const open = registry
        .list()
        .find((known) => known.location === computer && known.cwd === entry.cwd);
      if (open) await registry.close(open.id, true);
      // Removes the folder made for the chat, unless something is in it.
      await this.peer(computer, "DELETE", `${made}?failed=1`, undefined, this.signal);
    }
    await this.#kept(
      computer,
      this.store.remove((known) => known.chat === chat),
    );
    if (made)
      await this.#kept(computer, this.store.forgetFolder(computer, entry.leaderCwd, entry.cwd));
  }

  async #news({ computer, computerName, leader, cwd, leaderCwd, projectless }: LedEntry) {
    // Taken before the question: a chat recorded after it cannot be missing from the answer.
    const own = this.store.chats.filter(
      (entry) =>
        entry.computer === computer && entry.leader === leader && entry.cwd === cwd && !entry.end,
    );
    const query = { type: "chats.led.news", leader };
    const reply = await this.command(computer, cwd, query, this.signal);
    const news = LedNewsSchema.parse(reply.news);
    for (const { chat, seen } of own) {
      const there = news.states.find((state) => state.chat === chat);
      const write = there
        ? this.store.patch(chat, {
            state: there.state,
            seen: true,
            ...(there.sandbox ? {} : { base: null }),
          })
        : seen
          ? this.store.remove((known) => known.chat === chat)
          : undefined;
      if (write) await this.#kept(computer, write);
    }
    if (news.prompt === null) return;
    const prompt = [
      awayNotice.trim().replace("{computer}", markdownValue(computerName)),
      news.prompt,
    ].join("\n\n");
    const ids = news.chats.map((chat) => chat.news);
    if (!(await this.#wake(computer, { leader, leaderCwd, projectless }, prompt, ids))) return;
    const heard = { type: "chats.led.heard", leader, chats: news.chats };
    await this.command(computer, cwd, heard, this.signal);
  }

  /** The computer left the list: each leader is told once, then its chats are forgotten. */
  async #removed(entries: LedEntry[]) {
    // What a leader had stopped or never started is not news for it.
    const ended = (known: LedEntry) => known.end !== undefined && entries.includes(known);
    await this.#kept("removed", this.store.remove(ended));
    const open = entries.filter((entry) => !entry.end);
    for (const entry of new Map(open.map((e) => [e.leader, e])).values()) {
      const { computer, leader } = entry;
      const own = open.filter((known) => known.leader === leader);
      const prompt = [
        removedNotice.trim().replace("{computer}", markdownValue(entry.computerName)),
        ...own.map((known) => `- ${markdownValue(known.title)} (id: ${known.chat})`),
      ].join("\n");
      const ids = own.map((known) => known.chat);
      const told = (known: LedEntry) => known.computer === computer && known.leader === leader;
      if (await this.#wake(computer, entry, prompt, ids))
        await this.#kept(computer, this.store.remove(told));
    }
  }

  async #wake(
    computer: string,
    to: Pick<LedEntry, "leader" | "leaderCwd" | "projectless">,
    prompt: string,
    ids: string[],
  ) {
    const id = createHash("sha256")
      .update([computer, ...ids].sort().join("\n"))
      .digest("hex");
    const folder = { cwd: to.leaderCwd, projectless: to.projectless };
    const command = { type: "chats.wake", sessionId: to.leader, prompt, id };
    // Noted first: the run may end before the answer of this command is read.
    this.#waiting.set(to.leader, computer);
    const reply = await ask(this.#host, null, folder, command, WAKE_MS, this.signal);
    const { accepted } = Woken.parse(reply);
    if (accepted) this.#waiting.delete(to.leader);
    return accepted;
  }
}
