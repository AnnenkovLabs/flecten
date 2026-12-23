import { randomBytes, randomUUID } from "node:crypto";
import { hostname } from "node:os";
import { join } from "node:path";
import { z } from "zod";
import { ComputerIdSchema } from "../../shared/computers";
import { type Move, MoveLookSchema, MoveSchema } from "../../shared/moves";
import type { WireCommand } from "../daemon/command-check";
import { movesChanged } from "../daemon/wire";
import type { WorkspaceRegistry } from "../daemon/workspaces";
import { MoveError } from "../move/error";
import { canonicalPath } from "../util/canonical-path";
import { redact } from "../util/redact";
import type { Connection } from "./connection";
import { ASK_MS, ask, type MoveHost } from "./move-host";
import { MoveRun } from "./move-run";
import { DAY_MS, type Journal, MoveStore } from "./move-store";

const EVENT_MS = 200;

const Path = z.string().min(1).max(4096);
const Location = z.union([z.literal("local"), ComputerIdSchema]).nullish();
const SessionId = z.string().min(1).max(200);
const From = z.object({ location: Location, cwd: Path });
const Look = z.object({ from: From, sessionId: SessionId });
const Start = Look.extend({
  to: z.object({ location: Location, cwd: Path.optional() }),
  include: z.string().min(1).max(4096).array().max(200).optional(),
});
const Id = z.object({ id: z.string() });
const Looked = z.object({ look: MoveLookSchema });

export interface MovesOptions {
  profile: string;
  registry(): WorkspaceRegistry;
  connection(id: string): Connection | undefined;
  announce(message: Record<string, unknown>): void;
  /** The folders or chats of this computer changed. */
  refresh(): void;
  log(line: string): void;
}

const here = (location: string | null | undefined) =>
  !location || location === "local" ? null : location;

/** One side of a move, checked to be able to take part. */
interface End {
  location: string | null;
  name: string;
  /** Null for a target whose folder is still to be made. */
  cwd: string | null;
  projectless: boolean;
}

/** The `computers.move*` commands: chats on their way from one computer to another. */
export class Moves {
  readonly #stop = new AbortController();
  readonly #runs = new Map<string, MoveRun>();
  readonly #tasks = new Set<Promise<unknown>>();
  /** Chats whose move is being prepared. */
  readonly #starting = new Set<string>();
  readonly #store: MoveStore;
  readonly #host: MoveHost;
  #loaded: Promise<void> | undefined;
  #event: ReturnType<typeof setTimeout> | undefined;

  constructor(private readonly options: MovesOptions) {
    this.#store = new MoveStore(options.profile, options.log);
    this.#host = {
      profile: options.profile,
      stop: this.#stop.signal,
      connection: options.connection,
      request: async (location, folder, command, timeoutMs) => {
        const workspace = options.registry().open({
          ...folder,
          ...(location === null ? {} : { location }),
        });
        return workspace.request({ ...command, requestId: randomUUID() }, timeoutMs);
      },
      save: (journal) => this.#store.save(journal),
      changed: () => this.#changed(),
      refresh: () => options.refresh(),
    };
  }

  /** Goes on with what an earlier daemon left unfinished. */
  start() {
    this.#loaded ??= this.#store
      .load()
      .then((journals) => {
        // A move asked for while these were being read is already under way.
        for (const journal of journals) if (!this.#runs.has(journal.id)) this.#run(journal);
      })
      .catch((error: unknown) => this.options.log(`computers: ${redact(String(error))}`));
  }

  /** Ends the work before the runtimes close; the journals stay as they are. */
  halt() {
    this.#stop.abort();
    clearTimeout(this.#event);
  }

  async stop() {
    this.halt();
    await this.#loaded;
    await Promise.allSettled(this.#tasks);
  }

  removed(location: string) {
    for (const run of this.#runs.values()) run.removed(location);
  }

  readonly commands: Record<string, (command: WireCommand) => Promise<Record<string, unknown>>> = {
    "computers.move.look": async (command) => {
      const { from, sessionId } = Look.parse(command);
      return { look: await this.#look(this.#end(from, "from"), sessionId) };
    },
    "computers.move": async (command) => this.#begin(Start.parse(command)),
    "computers.move.cancel": async (command) => {
      const { id } = Id.parse(command);
      await this.#loaded;
      const run = this.#runs.get(id);
      if (!run) throw new MoveError("failed", "This move is not known.");
      await run.takeBack();
      this.#changed();
      return { move: MoveSchema.parse(run.journal) };
    },
    "computers.moves": async () => {
      await this.#loaded;
      return { moves: this.#list() };
    },
  };

  /** A side of a move as named by a command, refused when it cannot take part now. */
  #end(
    input: { location?: string | null | undefined; cwd?: string | undefined },
    end: string,
  ): End {
    const location = here(input.location);
    if (location === null) {
      const cwd = input.cwd === undefined ? null : canonicalPath(input.cwd);
      const projectless = cwd === canonicalPath(join(this.options.profile, "projectless"));
      return { location, name: hostname().slice(0, 80) || "Computer", cwd, projectless };
    }
    const connection = this.options.connection(location);
    if (!connection) throw new MoveError("offline", "This computer is not in the list.");
    if (connection.status === "outdated")
      throw new MoveError("outdated", `Flecten on the ${end} computer is too old.`);
    if (connection.status !== "online") throw new MoveError("offline", "The computer is offline.");
    if (!connection.computer().features.includes("move"))
      throw new MoveError("outdated", `Flecten on the ${end} computer is too old.`);
    const cwd = input.cwd ?? null;
    const projectless = connection.projects.some(
      (project) => project.path === cwd && project.projectRoot === null,
    );
    return { location, name: connection.saved.name, cwd, projectless };
  }

  async #look(from: End, sessionId: string) {
    const { location, cwd, projectless } = from;
    if (!cwd) throw new MoveError("failed", "The chat has no folder.");
    const command = { type: "chat.move.look", sessionId };
    const folder = { cwd, projectless };
    const signal = this.#stop.signal;
    const reply = await ask(this.#host, location, folder, command, ASK_MS, signal);
    return Looked.parse(reply).look;
  }

  async #begin({ from: source, sessionId, to: target, include }: z.infer<typeof Start>) {
    await this.#loaded;
    if (here(source.location) === here(target.location))
      throw new MoveError("failed", "The chat is already on that computer.");
    const from = this.#end(source, "source");
    const to = this.#end(target, "target");
    const running = [...this.#runs.values()].some(
      (run) => run.active && run.journal.sessionId === sessionId,
    );
    if (running || this.#starting.has(sessionId))
      throw new MoveError("busy", "This chat is already moving.");
    this.#starting.add(sessionId);
    try {
      const look = await this.#look(from, sessionId);
      const [problem] = look.problems;
      if (problem) throw new MoveError(problem, "The chat cannot move now.");
      const journal: Journal = {
        id: `mv_${randomBytes(8).toString("hex")}`,
        sessionId,
        title: look.title,
        from: { location: from.location, name: from.name, cwd: from.cwd ?? source.cwd },
        to: { location: to.location, name: to.name, cwd: to.cwd },
        state: "moving",
        phase: "packing",
        bytes: 0,
        total: 0,
        error: null,
        detail: null,
        startedAt: new Date().toISOString(),
        landed: null,
        include: include ?? [],
        projectless: { from: from.projectless, to: to.projectless },
        newFolder: to.cwd === null,
        manifest: null,
        taking: false,
        owes: false,
        finishedAt: null,
      };
      await this.#store.save(journal);
      const move = MoveSchema.parse(journal);
      this.#run(journal);
      this.#changed();
      return { move };
    } finally {
      this.#starting.delete(sessionId);
    }
  }

  #run(journal: Journal) {
    if (this.#stop.signal.aborted) return;
    const run = new MoveRun(this.#host, journal);
    this.#runs.set(journal.id, run);
    const task = run
      .run()
      .catch((error: unknown) => {
        if (!this.#stop.signal.aborted)
          this.options.log(`computers: move ${journal.id}: ${redact(String(error))}`);
      })
      .finally(() => this.#tasks.delete(task));
    this.#tasks.add(task);
  }

  #list(): Move[] {
    return [...this.#runs.values()]
      .filter(
        ({ journal }) =>
          !journal.finishedAt || Date.now() - Date.parse(journal.finishedAt) < DAY_MS,
      )
      .map((run) => MoveSchema.parse(run.journal))
      .sort((left, right) => left.startedAt.localeCompare(right.startedAt));
  }

  #changed() {
    if (this.#stop.signal.aborted) return;
    this.#event ??= setTimeout(() => {
      this.#event = undefined;
      this.options.announce(movesChanged(this.#list()));
    }, EVENT_MS);
  }
}
