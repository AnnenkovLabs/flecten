import { setTimeout as sleep } from "node:timers/promises";
import { type ModelChoice, ModelChoiceSchema } from "../../shared/model-choice";
import type { SkillCard, SkillCardsSnapshot } from "../../shared/skills";
import type { Usage } from "../core/types";
import { TransportError } from "../providers/transport";
import { writeSkillCard } from "../skills/card-writer";
import type { SkillModel } from "../skills/inference";
import { skillTextRevision } from "../skills/load";
import type { Skill } from "../skills/schema";
import { SkillCardStore } from "../store/skill-cards";

const PARALLEL = 16;
const CARD_TIMEOUT_MS = 180_000;
const RATE_WAIT_MS = 2_000;
const MAX_RATE_WAIT_MS = 60_000;

/** How long to wait out a short request limit, or undefined when waiting would not help. */
function rateWaitMs(error: unknown): number | undefined {
  if (!(error instanceof TransportError) || error.status !== 429) return undefined;
  if (error.limitKind !== undefined && error.limitKind !== "rate") return undefined;
  const wait = Math.max(error.retryAfterMs ?? 0, RATE_WAIT_MS);
  return wait <= MAX_RATE_WAIT_MS ? wait : undefined;
}

/** Cards for the current text of these skills. */
async function cardsFor(
  skills: readonly Skill[],
  store: SkillCardStore,
): Promise<Map<string, SkillCard>> {
  // A damaged file costs accuracy, not the selection itself.
  const { cards } = await store.read().catch(() => ({ cards: {} as never }));
  const found = new Map<string, SkillCard>();
  await Promise.all(
    skills.map(async (skill) => {
      const revision = await skillTextRevision(skill);
      const card = revision ? (cards as Record<string, SkillCard>)[revision] : undefined;
      if (card) found.set(skill.name, card);
    }),
  );
  return found;
}

/** The line that tells the agent when to open each skill, for the skills that have one. */
export async function skillMoments(skills: readonly Skill[]): Promise<Map<string, string>> {
  const cards = await cardsFor(skills, new SkillCardStore());
  return new Map([...cards].flatMap(([name, { when }]) => (when ? [[name, when]] : [])));
}

export interface SkillCardsDeps {
  enabled(): boolean;
  skills(): readonly Skill[];
  target(choice: ModelChoice): SkillModel & { price(usage: Usage): number | undefined };
  store?: SkillCardStore;
}

interface Job {
  controller: AbortController;
  settled: Promise<void>;
}

/** Writes skill metadata on request only: the user picks the model and starts the job. */
export class SkillCards {
  readonly #deps: SkillCardsDeps;
  readonly #store: SkillCardStore;
  #job: Job | undefined;
  #state: SkillCardsSnapshot["state"] = "idle";
  #progress = { total: 0, done: 0 };
  #failed: SkillCardsSnapshot["failed"] = [];
  #usage: SkillCardsSnapshot["usage"] = { input: 0, output: 0, cached: 0 };

  constructor(deps: SkillCardsDeps) {
    this.#deps = deps;
    this.#store = deps.store ?? new SkillCardStore();
  }

  lookup(skills: readonly Skill[]): Promise<Map<string, SkillCard>> {
    return cardsFor(skills, this.#store);
  }

  async snapshot(): Promise<SkillCardsSnapshot> {
    const skills = this.#described();
    const [cards, store] = await Promise.all([this.lookup(skills), this.#store.read()]);
    return {
      enabled: this.#deps.enabled(),
      state: this.#state,
      ready: skills.flatMap(({ name }) => {
        const card = cards.get(name);
        return card?.when ? [{ name, card }] : [];
      }),
      missing: skills.filter(({ name }) => !cards.get(name)?.when).map(({ name }) => name),
      progress: { ...this.#progress },
      failed: [...this.#failed],
      ...(store.model ? { model: store.model } : {}),
      usage: { ...this.#usage },
    };
  }

  async write(input: unknown, all = false): Promise<SkillCardsSnapshot> {
    if (this.#job) throw new Error("Skill metadata is already being written.");
    const choice = ModelChoiceSchema.parse(input);
    const target = this.#deps.target(choice);
    const controller = new AbortController();
    const job: Job = { controller, settled: Promise.resolve() };
    this.#job = job;
    try {
      await this.#store.saveModel(choice);
      const installed = this.#described();
      const known = all ? undefined : await this.lookup(installed);
      const pending = installed.filter((skill) => !known?.get(skill.name)?.when);
      this.#state = "writing";
      this.#progress = { total: pending.length, done: 0 };
      this.#failed = [];
      this.#usage = { input: 0, output: 0, cached: 0, costUsd: 0 };
      job.settled = this.#run(target, pending, installed, controller.signal).finally(() => {
        if (this.#job === job) this.#job = undefined;
      });
    } catch (error) {
      this.#job = undefined;
      throw error;
    }
    return this.snapshot();
  }

  async cancel(): Promise<SkillCardsSnapshot> {
    const job = this.#job;
    job?.controller.abort();
    await job?.settled;
    return this.snapshot();
  }

  async dispose(): Promise<void> {
    this.#job?.controller.abort();
    await this.#job?.settled;
  }

  /** The bundled skills ship with descriptions that already say when to use them. */
  #described(): Skill[] {
    return this.#deps
      .skills()
      .filter((skill) => skill.trust === "trusted" && skill.source !== "builtin");
  }

  async #run(
    target: ReturnType<SkillCardsDeps["target"]>,
    pending: readonly Skill[],
    installed: readonly Skill[],
    signal: AbortSignal,
  ): Promise<void> {
    const queue = [...pending];
    const worker = async (onStart = () => {}) => {
      for (let skill = queue.shift(); skill && !signal.aborted; skill = queue.shift()) {
        await this.#writeOne(target, skill, installed, signal, onStart);
        // A card that failed before its first token must not hold the others back.
        onStart();
      }
    };
    // The others start with the first answer's first token, when the shared prefix can be cached.
    const warm = Promise.withResolvers<void>();
    const first = worker(warm.resolve);
    await Promise.race([warm.promise, first]);
    await Promise.all([first, ...Array.from({ length: PARALLEL - 1 }, () => worker())]);
    this.#state = signal.aborted ? "cancelled" : this.#failed.length > 0 ? "error" : "idle";
  }

  async #writeOne(
    target: ReturnType<SkillCardsDeps["target"]>,
    skill: Skill,
    installed: readonly Skill[],
    signal: AbortSignal,
    onStart: () => void,
  ): Promise<void> {
    try {
      const revision = await skillTextRevision(skill);
      const limit = AbortSignal.any([signal, AbortSignal.timeout(CARD_TIMEOUT_MS)]);
      const attempt = (): Promise<SkillCard> =>
        writeSkillCard(
          target,
          skill,
          installed,
          (usage) => this.#charge(usage, target.price(usage)),
          limit,
          onStart,
        ).catch(async (error: unknown) => {
          // One card's request limit would otherwise fail every card waiting behind it.
          const wait = rateWaitMs(error);
          if (wait === undefined) throw error;
          await sleep(wait, undefined, { signal: limit });
          return attempt();
        });
      const card = await attempt();
      if (!revision) throw new Error("The skill file is no longer readable.");
      await this.#store.saveCard(revision, card);
      this.#progress.done += 1;
    } catch (error) {
      if (signal.aborted) return;
      this.#failed.push({
        name: skill.name,
        message: (error instanceof Error ? error.message : String(error)).slice(0, 500),
      });
    }
  }

  #charge(usage: Usage, costUsd: number | undefined): void {
    const { costUsd: total, ...current } = this.#usage;
    this.#usage = {
      input: current.input + usage.input,
      output: current.output + usage.output,
      cached: current.cached + usage.cached,
      ...(total === undefined || costUsd === undefined ? {} : { costUsd: total + costUsd }),
    };
  }
}
