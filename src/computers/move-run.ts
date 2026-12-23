import { setTimeout as sleep } from "node:timers/promises";
import { z } from "zod";
import { type MoveErrorCode, MoveLandedSchema, MoveManifestSchema } from "../../shared/moves";
import { MoveError } from "../move/error";
import { movesDir } from "../move/folder";
import { SANDBOX_WAIT_MS } from "../sandbox/setup";
import { redact } from "../util/redact";
import { localSide, peerSide, transfer } from "./move-files";
import {
  ASK_MS,
  ask,
  connectionOf,
  type End,
  type MoveHost,
  makeTarget,
  removeSide,
  roomThere,
} from "./move-host";
import type { Journal } from "./move-store";

const RETRY_MS = [1_000, 2_000, 4_000, 8_000, 15_000, 30_000] as const;
/** Failures in a row while both computers are reachable, long enough to notice a lost one. */
const TRIES = 6;
const STEP_MS = 10 * 60_000;
/** A landing may set up a sandbox there, and `landed` waits behind it: the runtime answers first. */
const LAND_MS = SANDBOX_WAIT_MS + 60_000;

const Commits = z.object({ commits: z.string().array().max(4000) });
const Known = z.object({ known: z.string().array().max(200) });
const Packed = z.object({ manifest: MoveManifestSchema });
const Landed = z.object({ landed: MoveLandedSchema });
const MaybeLanded = z.object({ landed: MoveLandedSchema.nullable() });

/** One move from its journal to its end; after a restart it goes on from the phase written there. */
export class MoveRun {
  readonly #cancel = new AbortController();
  /** The computer of that end was removed from the list; only that ends talking to it. */
  readonly #removed = { from: new AbortController(), to: new AbortController() };

  constructor(
    private readonly host: MoveHost,
    readonly journal: Journal,
  ) {
    if (journal.taking) this.#cancel.abort();
    // Removed while this daemon was not running.
    for (const { location } of [journal.from, journal.to])
      if (location !== null && !host.connection(location)) this.removed(location);
  }

  get active() {
    return this.journal.state === "moving" || this.journal.state === "unknown";
  }

  /** Stops and gives the chat back. Too late once it arrived. */
  async takeBack() {
    if (!this.active || this.journal.landed) return;
    this.journal.taking = true;
    await this.#save();
    this.#cancel.abort();
  }

  removed(location: string) {
    for (const end of ["from", "to"] as const)
      if (this.journal[end].location === location) this.#removed[end].abort();
  }

  async run() {
    if (this.active) await this.#move();
    if (this.journal.owes && !this.host.stop.aborted) await this.#deliverClose();
  }

  get #live() {
    const { from, to } = this.#removed;
    return AbortSignal.any([this.host.stop, this.#cancel.signal, from.signal, to.signal]);
  }

  /** For talking to one end about what must be finished: taking back does not cut it off. */
  #reach(end: End) {
    return AbortSignal.any([this.host.stop, this.#removed[end].signal]);
  }

  async #move() {
    const { journal } = this;
    const interrupted = journal.phase === "landing";
    try {
      // Landing is taken back by asking the other side, finishing not at all.
      if (journal.phase !== "finishing") this.#live.throwIfAborted();
      if (journal.phase === "packing") await this.#pack();
      if (journal.phase === "sending") await this.#send();
      if (journal.phase === "landing") await this.#land(interrupted);
      await this.#finish();
    } catch (error) {
      if (this.host.stop.aborted) return;
      await this.#abandon(error).catch((failed: unknown) => {
        if (!this.host.stop.aborted) return this.#end("failed", "failed", failed);
      });
    }
  }

  async #pack() {
    const { journal, host } = this;
    const { from, to, sessionId, id } = journal;
    const signal = this.#live;
    await this.#patiently(["from", "to"], signal, async () => {
      if (!journal.to.cwd) {
        journal.to.cwd = await makeTarget(host, journal, signal);
        await this.#save();
      }
      let known: string[] = [];
      if (!journal.newFolder) {
        const command = { type: "chat.move.commits", sessionId };
        const { commits } = Commits.parse(await this.#ask("from", command, ASK_MS, signal));
        const query = { type: "chat.move.known", commits };
        known = Known.parse(await this.#ask("to", query, ASK_MS, signal)).known;
      }
      const command = {
        type: "chat.move.pack",
        sessionId,
        moveId: id,
        known,
        // As the computer of the chat knows the target: null is the computer of this daemon.
        to: { location: to.location, name: to.name },
        include: journal.include,
      };
      // Not cut off by taking back: the chat is given back only after packing is over.
      const stop = this.#reach("from");
      const { manifest } = Packed.parse(await this.#ask("from", command, STEP_MS, stop));
      journal.manifest = manifest;
      journal.title = manifest.title;
      journal.total = manifest.files.reduce((sum, file) => sum + file.bytes, 0);
    });
    signal.throwIfAborted();
    if (!from.cwd) throw new Error("The move has no source.");
    await this.#enter("sending");
  }

  async #send() {
    const { journal, host } = this;
    const { manifest, from, to, id } = journal;
    if (!manifest) throw new Error("The move has no package.");
    const signal = this.#live;
    const side = (location: string | null) =>
      location === null
        ? localSide(movesDir(host.profile, id))
        : peerSide(connectionOf(this.host, location), id);
    await this.#patiently(["from", "to"], signal, async () => {
      const space = await roomThere(host, journal, signal);
      if (!space) throw new MoveError("no_space", "Not enough free space there.");
      await transfer(
        manifest.files,
        side(from.location),
        side(to.location),
        signal,
        (bytes: number) => {
          journal.bytes = bytes;
          host.changed();
        },
      );
    });
    await this.#enter("landing");
  }

  /** `asked`: the command may have arrived before, so the other side is asked first. */
  async #land(asked: boolean) {
    const { journal } = this;
    const signal = this.#live;
    let sent = asked;
    if (this.#away(["to"])) await this.#state("unknown");
    journal.landed = await this.#patiently(["to"], signal, async () => {
      await this.#state("moving");
      try {
        if (sent) {
          const query = { type: "chat.move.landed", moveId: journal.id };
          const { landed } = MaybeLanded.parse(await this.#ask("to", query, LAND_MS, signal));
          if (landed) return landed;
        }
        sent = true;
        const command = { type: "chat.move.land", manifest: journal.manifest };
        return Landed.parse(await this.#ask("to", command, LAND_MS, signal)).landed;
      } catch (error) {
        if (!(error instanceof MoveError) && this.#away(["to"])) await this.#state("unknown");
        throw error;
      }
    });
  }

  async #finish() {
    const { journal, host } = this;
    const { landed, to } = journal;
    if (!landed) throw new Error("The chat did not arrive.");
    journal.state = "moving";
    journal.taking = false;
    await this.#enter("finishing");
    const peer = { location: to.location, name: to.name, cwd: landed.cwd };
    await this.#settle({ outcome: "left", to: peer });
    await removeSide(host, journal, "from", false);
    await removeSide(host, journal, "to", false);
    await this.#end("done", null);
  }

  /** The move does not go on: the chat is given back, unless it turns out to have arrived. */
  async #abandon(error: unknown) {
    const { journal, host } = this;
    // It arrived, only settling the source did not work out.
    if (journal.landed) return this.#end("done", null, error);
    const code: MoveErrorCode = this.#cancel.signal.aborted
      ? "closed"
      : error instanceof MoveError && error.code !== "chat_moved"
        ? error.code
        : this.#removed.from.signal.aborted ||
            this.#removed.to.signal.aborted ||
            this.#away(["from", "to"])
          ? "offline"
          : "failed";
    const target = this.#removed.to.signal;
    if (journal.phase === "landing" && !target.aborted) {
      const landed = await this.#close();
      if (landed) {
        journal.landed = landed;
        return this.#finish();
      }
      if (landed === undefined && !target.aborted) journal.owes = true;
    }
    // A folder made over there can only be taken away once that computer is back.
    if (journal.newFolder && journal.to.cwd && !target.aborted && this.#away(["to"]))
      journal.owes = true;
    await this.#settle({ outcome: "stayed" });
    await removeSide(host, journal, "from", true);
    // A target that still has to hear about it keeps the package until then.
    if (!journal.owes) await removeSide(host, journal, "to", true);
    await this.#end("failed", code, this.#cancel.signal.aborted ? undefined : error);
  }

  /** Tells the source how the move ended, however often it takes: only its removal ends that. */
  async #settle(end: Record<string, unknown>) {
    const { sessionId, id } = this.journal;
    const signal = this.#reach("from");
    const command = { type: "chat.move.settle", sessionId, moveId: id, ...end };
    const step = () =>
      this.#ask("from", command, ASK_MS, signal).catch((error: unknown) => {
        // The chat takes no message until this is heard: a refusal is asked again as well.
        throw new Error("The source did not settle the move.", { cause: error });
      });
    try {
      await this.#patiently(["from"], signal, step, Number.POSITIVE_INFINITY);
    } catch (error) {
      if (!this.#removed.from.signal.aborted) throw error;
    }
  }

  /** Closes the id at the target. Undefined when it cannot be asked now. */
  async #close() {
    const command = { type: "chat.move.landed", moveId: this.journal.id, close: true };
    const signal = this.#reach("to");
    for (let attempt = 0; attempt < 3; attempt += 1) {
      if (this.#away(["to"])) return undefined;
      try {
        const reply = await this.#ask("to", command, LAND_MS, signal);
        return MaybeLanded.parse(reply).landed;
      } catch (error) {
        if (this.host.stop.aborted) throw error;
        if (signal.aborted) return undefined;
        await sleep(RETRY_MS[attempt], undefined, { signal: this.host.stop });
      }
    }
    return undefined;
  }

  /** The move ended while the target was away. Now it is told, however late. */
  async #deliverClose() {
    const { journal, host } = this;
    const { id, sessionId, from } = journal;
    const signal = this.#reach("to");
    const forever = <T>(step: () => Promise<T>) =>
      this.#patiently(["to"], signal, step, Number.POSITIVE_INFINITY);
    try {
      const query = { type: "chat.move.landed", moveId: id, close: true };
      const { landed } = await forever(async () =>
        MaybeLanded.parse(await this.#ask("to", query, LAND_MS, signal)),
      );
      if (landed) {
        // The copy there is the older one: it stays, marked as gone towards the source.
        const command = {
          type: "chat.move.settle",
          sessionId,
          moveId: id,
          outcome: "left",
          to: { location: from.location, name: from.name, cwd: from.cwd },
        };
        await forever(() =>
          this.#ask("to", command, ASK_MS, signal).catch((error: unknown) => {
            // Someone works in that copy right now: asked again until it is idle.
            if (error instanceof MoveError && error.code === "busy") throw new Error(error.message);
            throw error;
          }),
        );
        journal.detail = "It had arrived after all. The copy there is marked as moved away.";
      }
      await removeSide(host, journal, "to", !landed);
    } catch (error) {
      if (host.stop.aborted) return;
      if (!this.#removed.to.signal.aborted)
        journal.detail = redact(error instanceof Error ? error.message : String(error));
    }
    journal.owes = false;
    await this.#save();
    host.changed();
  }

  async #end(state: "done" | "failed", code: MoveErrorCode | null, error?: unknown) {
    const { journal } = this;
    journal.state = state;
    journal.error = code;
    if (error !== undefined)
      journal.detail = redact(error instanceof Error ? error.message : String(error));
    journal.finishedAt = new Date().toISOString();
    await this.#save();
    this.host.changed();
    this.host.refresh();
  }

  async #enter(phase: Journal["phase"]) {
    this.journal.phase = phase;
    await this.#save();
    this.host.changed();
  }

  async #state(state: "moving" | "unknown") {
    if (this.journal.state === state) return;
    this.journal.state = state;
    await this.#save();
    this.host.changed();
  }

  #save() {
    return this.host.save(this.journal);
  }

  #away(ends: End[]) {
    return ends.some((end) => {
      const { location } = this.journal[end];
      return location !== null && this.host.connection(location)?.status !== "online";
    });
  }

  /**
   * Repeats a step until there is an answer. A computer that is away is waited for as long as it
   * takes; only failures while everything is reachable are counted.
   */
  async #patiently<T>(
    ends: End[],
    signal: AbortSignal,
    step: () => Promise<T>,
    tries = TRIES,
  ): Promise<T> {
    for (let failures = 0; ; ) {
      for (const end of ends) {
        const { location } = this.journal[end];
        if (location !== null) await connectionOf(this.host, location).whenOnline(signal);
      }
      signal.throwIfAborted();
      try {
        return await step();
      } catch (error) {
        signal.throwIfAborted();
        if (error instanceof MoveError) throw error;
        if (this.#away(ends)) continue;
        failures += 1;
        if (failures >= tries) throw error;
        await sleep(RETRY_MS[Math.min(failures, RETRY_MS.length) - 1], undefined, { signal });
      }
    }
  }

  #ask(
    end: End,
    command: Record<string, unknown> & { type: string },
    timeoutMs: number,
    signal: AbortSignal,
  ) {
    const { location, cwd } = this.journal[end];
    if (!cwd) throw new Error("The folder there is not known yet.");
    const folder = { cwd, projectless: this.journal.projectless[end] };
    return ask(this.host, location, folder, command, timeoutMs, signal);
  }
}
