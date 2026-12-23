import type { SkillCard, SkillReference } from "../../shared/skills";
import { safeMemoryText } from "../core/memory/sources";
import type { SkillDelivery, SkillSessionPort } from "../core/skills/types";
import type { Event, Message, Usage } from "../core/types";
import { deliveryReference, renderSkillDelivery } from "../skills/delivery-text";
import type { SkillModel } from "../skills/inference";
import { type LoadedSkill, loadSkill } from "../skills/load";
import type { Skill } from "../skills/schema";
import { type ScoutSituation, type SkillPick, scoutSkills } from "../skills/scout";
import { activate, deliveredActivation, type SkillActivations } from "../skills/tool";
import { SkillConversations } from "./skill-conversation";

const SCOUT_TIMEOUT_MS = 60_000;
const NEED_TIMEOUT_MS = 45_000;
const NEED_MAX_TOKENS = 10_000;
const MAX_RECEIVERS = 128;

const WORKER_RECIPIENT =
  "the Worker, which carries out the task with tools. Another agent talks to the user and words the final reply, so leave out skills that only shape how a reply is written.";
const SINGLE_RECIPIENT = "the agent that carries out the task and writes the reply to the user.";

interface Receiver {
  /** Chat that holds the user's conversation; the Worker of a chat is a separate receiver. */
  owner: string;
  recipient: string;
  search?: AbortController;
  picks: SkillPick[];
}

export interface SkillScoutDeps {
  enabled(): boolean;
  /** Trusted skills this project may use right now. */
  skills(): readonly Skill[];
  cards(skills: readonly Skill[]): Promise<ReadonlyMap<string, SkillCard>>;
  activations: SkillActivations;
  target(sessionId: string): SkillModel | undefined;
  /** A skill the user wants to be asked about is never added silently. */
  permitted(skill: Skill, sessionId: string): boolean;
  events(sessionId: string): Promise<readonly Event[]>;
  account(sessionId: string, target: SkillModel, usage: Usage, durationMs: number): void;
  secrets(): readonly string[];
}

/**
 * Chooses skills in a separate request while the agent is already working. The choice starts when
 * the user sends a message, so it usually ends before the Worker receives its task. The chat's own
 * cached prefix is never touched: ready skills are appended at the next step boundary.
 */
export class SkillScout implements SkillSessionPort {
  readonly #deps: SkillScoutDeps;
  readonly #receivers = new Map<string, Receiver>();
  readonly #conversations: SkillConversations;
  readonly #running = new Set<Promise<void>>();
  #disposed = false;

  constructor(deps: SkillScoutDeps) {
    this.#deps = deps;
    this.#conversations = new SkillConversations((id) => deps.events(id));
  }

  note(event: Event): void {
    if (this.#disposed) return;
    if (event.type === "worker.event") {
      // Twin sent the work back: the correction may need know-how the first attempt lacked.
      const inner = event.event;
      if (inner.type === "session.started" && inner.actor === "twin")
        this.#consider(event.sessionId, inner.sessionId, WORKER_RECIPIENT, {
          title: "Correction after review",
          text: inner.prompt,
        });
      return;
    }
    if (event.type === "session.started") {
      if (event.internal || event.resumed || event.continuation || !event.prompt.trim()) return;
      const worker = event.role === "talker";
      this.#consider(
        event.sessionId,
        worker ? `${event.sessionId}_worker` : event.sessionId,
        worker ? WORKER_RECIPIENT : SINGLE_RECIPIENT,
        {
          title:
            event.actor === "twin"
              ? "Correction after review"
              : event.actor === "agent"
                ? "Task from another chat"
                : "New user message",
          text: event.prompt,
        },
        event.prompt,
      );
      if (event.actor !== "agent") this.#conversations.add(event.sessionId, "user", event.prompt);
      return;
    }
    if (event.type === "steer.applied") {
      const worker = this.#receivers.get(`${event.sessionId}_worker`);
      this.#consider(
        event.sessionId,
        worker ? `${event.sessionId}_worker` : event.sessionId,
        worker ? WORKER_RECIPIENT : SINGLE_RECIPIENT,
        {
          title:
            event.actor === "agent"
              ? "Message from another chat"
              : "New user message during the work",
          text: event.text,
        },
        event.text,
      );
      if (event.actor !== "agent") this.#conversations.add(event.sessionId, "user", event.text);
      return;
    }
    if (event.type === "message.finished") {
      this.#conversations.add(event.sessionId, "assistant", event.summary ?? event.text);
      return;
    }
    if (event.type === "session.finished") this.#drop(event.sessionId);
    if (event.type === "history.edited" || event.type === "history.selected") {
      this.#drop(event.sessionId);
      this.#drop(`${event.sessionId}_worker`);
      this.#conversations.forget(event.sessionId);
    }
  }

  async beforeTurn(
    sessionId: string,
    history: readonly Message[],
    maxTokens: number,
  ): Promise<SkillDelivery | undefined> {
    const receiver = this.#receivers.get(sessionId);
    const picks = receiver?.picks ?? [];
    const lost = this.#lost(sessionId, history);
    if (picks.length === 0 && lost.length === 0) return undefined;
    if (receiver) receiver.picks = [];
    return this.#deliver(sessionId, [...lost, ...picks], maxTokens);
  }

  /** The agent described know-how it lacks in the middle of its work. */
  async find(
    sessionId: string,
    need: string,
    signal: AbortSignal,
  ): Promise<SkillDelivery | undefined> {
    const receiver = this.#receivers.get(sessionId);
    const picks = await this.#select(
      receiver?.owner ?? sessionId,
      sessionId,
      receiver?.recipient ?? SINGLE_RECIPIENT,
      { title: "The agent needs know-how for its next step", text: need },
      AbortSignal.any([signal, AbortSignal.timeout(NEED_TIMEOUT_MS)]),
    );
    return this.#deliver(sessionId, picks, NEED_MAX_TOKENS, false);
  }

  async dispose(): Promise<void> {
    this.#disposed = true;
    for (const id of [...this.#receivers.keys()]) this.#drop(id);
    await Promise.allSettled([...this.#running]);
  }

  #drop(id: string): void {
    this.#receivers.get(id)?.search?.abort();
    this.#receivers.delete(id);
  }

  #consider(
    owner: string,
    id: string,
    recipient: string,
    next: ScoutSituation["next"],
    message?: string,
  ): void {
    this.#drop(id);
    const receiver: Receiver = { owner, recipient, picks: [] };
    this.#receivers.set(id, receiver);
    for (const oldest of this.#receivers.keys()) {
      if (this.#receivers.size <= MAX_RECEIVERS) break;
      this.#drop(oldest);
    }
    // The skills bundled with the app cover the app itself and stay available by name.
    if (!this.#deps.enabled() || !this.#deps.skills().some((skill) => skill.source !== "builtin"))
      return;
    const search = new AbortController();
    receiver.search = search;
    const task = this.#select(
      owner,
      id,
      recipient,
      next,
      AbortSignal.any([search.signal, AbortSignal.timeout(SCOUT_TIMEOUT_MS)]),
      message,
    ).then(
      (picks) => {
        if (!search.signal.aborted) receiver.picks = picks;
      },
      // The choice is an addition: the agent still sees the catalog and can load skills itself.
      () => undefined,
    );
    this.#running.add(task);
    void task.finally(() => this.#running.delete(task));
  }

  async #select(
    owner: string,
    id: string,
    recipient: string,
    next: ScoutSituation["next"],
    signal: AbortSignal,
    message?: string,
  ): Promise<SkillPick[]> {
    const target = this.#deps.target(owner);
    // A protected provider needs a person's approval for every skill.
    if (!target || target.provider.protection) return [];
    const skills = this.#deps.skills().filter((skill) => this.#deps.permitted(skill, id));
    if (skills.length === 0) return [];
    const safe = (text: string) => safeMemoryText(text, this.#deps.secrets());
    const [cards, conversation] = await Promise.all([
      this.#deps.cards(skills),
      this.#conversations.before(owner, message),
    ]);
    const active = [...(this.#deps.activations.get(id)?.keys() ?? [])];
    const picks = await scoutSkills(
      target,
      {
        skills,
        cards,
        situation: {
          recipient,
          active,
          conversation: conversation.map((entry) => ({ ...entry, text: safe(entry.text) })),
          next: { ...next, text: safe(next.text) },
        },
        onUsage: (usage, durationMs) => this.#deps.account(owner, target, usage, durationMs),
      },
      signal,
    );
    return picks.filter((pick) => !this.#deps.activations.get(id)?.has(pick.name));
  }

  /** Delivered skills stay in force until released, even when compaction removed their text. */
  #lost(sessionId: string, history: readonly Message[]): SkillPick[] {
    const active = this.#deps.activations.get(sessionId);
    if (!active) return [];
    const delivered = [...active.values()].filter((entry) => entry.delivered);
    if (delivered.length === 0) return [];
    const present = new Set(
      history.flatMap((message) =>
        message.role === "user"
          ? (message.skillReferences ?? []).map((reference) => reference.name)
          : [],
      ),
    );
    return delivered
      .filter((entry) => !present.has(entry.data.name))
      .map((entry) => ({ name: entry.data.name, reason: "Still active for this task." }));
  }

  async #deliver(
    sessionId: string,
    picks: readonly SkillPick[],
    maxTokens: number,
    delivered = true,
  ): Promise<SkillDelivery | undefined> {
    const byName = new Map(this.#deps.skills().map((skill) => [skill.name, skill]));
    const loaded = await Promise.all(
      picks.map(async (pick) => {
        const skill = byName.get(pick.name);
        return { pick, loaded: skill ? await loadSkill(skill) : undefined };
      }),
    );
    const ready: Array<{ pick: SkillPick; loaded: LoadedSkill & { ok: true } }> = [];
    for (const entry of loaded) {
      if (entry.loaded?.ok) ready.push({ pick: entry.pick, loaded: entry.loaded });
      else this.#release(sessionId, entry.pick.name);
    }
    const { text, included, tooLarge } = renderSkillDelivery(ready, maxTokens);
    for (const { pick } of tooLarge) this.#release(sessionId, pick.name);
    if (!text) return undefined;
    const references: SkillReference[] = included.map((entry) => deliveryReference(entry.loaded));
    for (const reference of references)
      activate(this.#deps.activations, sessionId, deliveredActivation(reference, delivered));
    return { text, references };
  }

  #release(sessionId: string, name: string): void {
    const active = this.#deps.activations.get(sessionId);
    if (!active?.get(name)?.delivered) return;
    active.delete(name);
    if (active.size === 0) this.#deps.activations.delete(sessionId);
  }
}
