import { rm } from "node:fs/promises";
import { hostname } from "node:os";
import { z } from "zod";
import { DaemonError } from "../daemon/problem";
import { movesDir } from "../move/folder";
import { redact } from "../util/redact";
import type { Connection } from "./connection";
import { LedDelivery, type LedOptions } from "./led-delivery";
import { folderKey, LedStore } from "./led-store";
import { type LedComputer, type LedRequest, LedRequestSchema } from "./led-wire";
import { localSide, peerSide, transfer } from "./move-files";

const Made = z.object({ cwd: z.string().min(1) });

const free = (load: ReturnType<LedOptions["load"]>) =>
  load ? Math.round(load.cores * (1 - load.cpu) * 10) / 10 : null;

/** The daemon side of chats led on other computers: it carries what a runtime here asks there. */
export class Led {
  readonly #store: LedStore;
  readonly #stop = new AbortController();
  readonly #delivery: LedDelivery;

  constructor(private readonly options: LedOptions) {
    this.#store = new LedStore(options.profile, options.log);
    this.#delivery = new LedDelivery(options, this.#store, this.#stop.signal);
  }

  async stop() {
    this.#stop.abort();
    await this.#delivery.settled();
    await this.#store.settled();
  }

  changed() {
    this.#delivery.changed();
  }

  observe(message: Record<string, unknown>) {
    this.#delivery.observe(message);
  }

  async handle(input: unknown, signal: AbortSignal): Promise<Record<string, unknown>> {
    try {
      const live = AbortSignal.any([signal, this.#stop.signal]);
      return await this.#answer(LedRequestSchema.parse(input), live);
    } catch (error) {
      if (error instanceof DaemonError) throw error;
      const message = error instanceof Error ? error.message : String(error);
      throw new DaemonError(409, "command_refused", redact(message));
    }
  }

  async #answer(request: LedRequest, signal: AbortSignal): Promise<Record<string, unknown>> {
    const store = this.#store;
    const delivery = this.#delivery;
    switch (request.op) {
      case "computers":
        return {
          self: {
            name: hostname().slice(0, 80) || "Computer",
            freeCores: free(this.options.load()),
            running: this.options.running(),
          },
          computers: [...this.options.connections()].map((connection) =>
            this.#described(connection, request.leaderCwd),
          ),
        };
      case "command": {
        const { computer, cwd, command } = request;
        return { reply: await delivery.command(computer, cwd, command, signal) };
      }
      case "folder": {
        const { computer, id, leaderCwd } = request;
        const body = { name: leaderCwd };
        const made = Made.parse(
          await delivery.peer(computer, "POST", `${id}/folder`, body, signal),
        );
        store.folders[folderKey(computer, leaderCwd)] = made.cwd;
        await store.save();
        return made;
      }
      case "transfer": {
        const { computer, id, file, direction } = request;
        const here = localSide(movesDir(this.options.profile, id));
        const there = peerSide(delivery.online(computer), id);
        const [from, to] = direction === "send" ? [here, there] : [there, here];
        await transfer([file], from, to, signal, () => undefined);
        return {};
      }
      case "clean": {
        const { computer, id } = request;
        await rm(movesDir(this.options.profile, id), { recursive: true, force: true });
        // A package left on a computer that is away is removed there a day later.
        await delivery.peer(computer, "DELETE", id, undefined, signal).catch(() => undefined);
        return {};
      }
      case "record":
        await store.put(request.entry);
        return {};
      case "entries":
        // A chat deleted over there changes nothing the computer tells by itself.
        for (const id of new Set(store.chats.map((entry) => entry.computer))) delivery.refresh(id);
        return {
          entries: store.chats
            // One being taken away is no chat any more.
            .filter((entry) => entry.leaderCwd === request.leaderCwd && entry.end !== "drop")
            .map((entry) => ({
              ...entry,
              online: this.options.connection(entry.computer)?.status === "online",
            })),
        };
      case "end": {
        const ending = store.chats.filter((entry) => request.chats.includes(entry.chat));
        for (const entry of ending)
          await store.patch(entry.chat, { end: request.drop ? "drop" : (entry.end ?? "stop") });
        await Promise.all(
          [...new Set(ending.map((entry) => entry.computer))].map((id) => delivery.run(id)),
        );
        const open = new Set(store.chats.filter((entry) => entry.end).map((entry) => entry.chat));
        return { delivered: request.chats.filter((chat) => !open.has(chat)) };
      }
      case "forget":
        delivery.forget(request.leader);
        await store.remove((entry) => entry.leader === request.leader);
        return {};
    }
  }

  #described(connection: Connection, leaderCwd: string): LedComputer {
    const { id, name, features } = connection.saved;
    const load = connection.load;
    return {
      id,
      name,
      online: connection.status === "online",
      able: features?.includes("chats") ?? false,
      freeCores: free(load),
      running: load?.running ?? null,
      models: connection.saved.models ?? null,
      projects: connection.projects
        .filter((project) => project.projectRoot !== null && !project.lines)
        .map((project) => ({
          path: project.path,
          repository: project.repository ?? null,
          trusted: project.trust === "trusted",
        })),
      made: this.#store.folders[folderKey(id, leaderCwd)] ?? null,
    };
  }
}
