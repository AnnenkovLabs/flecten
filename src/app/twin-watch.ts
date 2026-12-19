import { join } from "node:path";
import type { TwinDecision, TwinDelegateInput, TwinSnapshot } from "../../shared/twin";
import { memoryDigest, safeMemoryText } from "../core/memory/sources";
import { projectPaths, sessionPaths } from "../store/paths";
import type { InferenceTarget } from "../twin/inference";
import { wakeMessage } from "../twin/wake";
import { type TwinWorkspace, twinWorkspace } from "../twin/workspace";
import { TwinAgents } from "./twin-agent";

/** Limits the user already put on the project's agents. Twin never gets more than they have. */
export interface TwinAccess {
  network: boolean;
  deniedPaths: readonly string[];
  envAllowlist: readonly string[];
}

export interface TwinWatchOptions {
  cwd: string;
  secrets(): readonly string[];
  target(): InferenceTarget;
  /** The chat's own model, for when the one chosen for Twin does not answer. */
  fallback?(): InferenceTarget | undefined;
  access?(): TwinAccess;
}

/** The running side of Twin: agents that follow chats, and the places they may look at. */
export class TwinWatch {
  readonly #agents = new TwinAgents();
  readonly #folder: string;

  constructor(
    private readonly options: TwinWatchOptions,
    private readonly library: string,
  ) {
    this.#folder = projectPaths(options.cwd).flecten;
  }

  async look(
    input: TwinDelegateInput,
    entries: TwinSnapshot["entries"],
    signal: AbortSignal,
  ): Promise<TwinDecision> {
    const { cwd, secrets } = this.options;
    const chat = input.chatId ?? "unassigned";
    const place = this.#workspace(
      memoryDigest(chat).slice(0, 24),
      [this.#folder, this.library],
      true,
    );
    const message = wakeMessage(input, entries, {
      trajectory: input.chatId ? sessionPaths(cwd, input.chatId).events : undefined,
      library: this.library,
      desk: place.desk,
      browser: Boolean(place.sandbox && place.env.TWIN_BROWSER),
    });
    const decision = await this.withFallback(signal, (target) =>
      this.#agents.look(chat, target, place, message, signal),
    );
    const known = new Set(entries.map((entry) => entry.id));
    return {
      ...decision,
      voice: safeMemoryText(decision.voice, secrets()),
      instructions: safeMemoryText(decision.instructions, secrets()),
      entryIds: [...new Set(decision.entryIds)].filter((id) => known.has(id)),
    };
  }

  /** Histories can hold anything, so a learner that opens them stays offline. */
  learning(sources: readonly string[]): TwinWorkspace {
    return this.#workspace("learning", sources, false);
  }

  /** One broken provider must not switch Twin off: the chat's model takes the same question. */
  async withFallback<T>(
    signal: AbortSignal,
    run: (target: InferenceTarget) => Promise<T>,
  ): Promise<T> {
    const target = this.options.target();
    try {
      return await run(target);
    } catch (error) {
      const other = signal.aborted ? undefined : this.options.fallback?.();
      if (!other || (other.providerId === target.providerId && other.model === target.model))
        throw error;
      return run(other);
    }
  }

  release(chatId: string): Promise<void> {
    return this.#agents.close(chatId);
  }

  dispose(): Promise<void> {
    return this.#agents.dispose();
  }

  #workspace(name: string, roots: readonly string[], network: boolean): TwinWorkspace {
    const access = this.options.access?.();
    // ponytail: notes outlive a deleted chat; remove the desk together with session retention.
    return twinWorkspace({
      cwd: this.options.cwd,
      desk: join(this.#folder, "twin", name),
      roots,
      network: network && (access?.network ?? true),
      deniedPaths: access?.deniedPaths ?? [],
      envAllowlist: access?.envAllowlist ?? [],
    });
  }
}
