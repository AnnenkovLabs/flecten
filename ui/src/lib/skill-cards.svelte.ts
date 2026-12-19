import { z } from "zod";
import type { ModelChoice } from "../../../shared/model-choice";
import { type SkillCardsSnapshot, SkillCardsSnapshotSchema } from "../../../shared/skills";
import { requestAgent } from "./desktop";
import { t } from "./i18n.svelte";
import { toast } from "./toast.svelte";
import type { AgentEvent } from "./types";

type Response = Extract<AgentEvent, { type: "response" }>;
const DISMISSED_KEY = "flecten.skill-metadata-dismissed";
const POLL_MS = 1000;
const NamesSchema = z.array(z.string());

function dismissedNames(): string[] {
  try {
    const parsed = NamesSchema.safeParse(
      JSON.parse(globalThis.localStorage?.getItem(DISMISSED_KEY) ?? "[]"),
    );
    return parsed.success ? parsed.data : [];
  } catch {
    return [];
  }
}

function rememberNames(names: readonly string[]): void {
  try {
    globalThis.localStorage?.setItem(DISMISSED_KEY, JSON.stringify(names));
  } catch {
    // A read-only profile offers again after the next launch.
  }
}

/** Metadata status of the installed skills. The sidecar owns the job; this polls while it runs. */
export class SkillCardsStore {
  snapshot = $state<SkillCardsSnapshot | null>(null);
  open = $state(false);
  busy = $state(false);
  error = $state("");
  /** The model picked in this window but not used yet. */
  choice = $state<ModelChoice>();
  #poll: ReturnType<typeof setTimeout> | undefined;

  get writing(): boolean {
    return this.snapshot?.state === "writing";
  }

  /** Called when a run starts. A declined offer returns only for skills it did not name. */
  async offer(): Promise<void> {
    if (this.open || this.writing) return;
    const snapshot = await this.load();
    if (!snapshot?.enabled || snapshot.state === "writing") return;
    const dismissed = new Set(dismissedNames());
    if (snapshot.missing.some((name) => !dismissed.has(name))) this.open = true;
  }

  async load(): Promise<SkillCardsSnapshot | undefined> {
    return this.#request({ type: "skills.cards" });
  }

  async write(model: ModelChoice, all = false): Promise<void> {
    if (this.busy || this.writing) return;
    await this.#request({ type: "skills.cards.write", model, ...(all ? { all } : {}) });
  }

  async cancel(): Promise<void> {
    if (!this.busy) await this.#request({ type: "skills.cards.cancel" });
  }

  /** Closing hides a running job; closing the offer also declines it for these skills. */
  close(): void {
    this.open = false;
    if (!this.writing && this.snapshot) rememberNames(this.snapshot.missing);
  }

  dispose(): void {
    clearTimeout(this.#poll);
  }

  async #request(
    command:
      | { type: "skills.cards" | "skills.cards.cancel" }
      | { type: "skills.cards.write"; model: ModelChoice; all?: boolean },
  ): Promise<SkillCardsSnapshot | undefined> {
    clearTimeout(this.#poll);
    this.busy = command.type !== "skills.cards";
    const wasWriting = this.writing;
    try {
      const response = await requestAgent<Response>(command);
      const snapshot = SkillCardsSnapshotSchema.parse(response.skillCards);
      this.snapshot = snapshot;
      this.error = "";
      if (snapshot.state === "writing") this.#poll = setTimeout(() => void this.load(), POLL_MS);
      else if (wasWriting && !this.open && command.type === "skills.cards")
        toast.show(
          snapshot.failed.length > 0
            ? t("Some skill metadata was not written")
            : t("Skill metadata is ready"),
        );
      return snapshot;
    } catch (error) {
      this.error = error instanceof Error ? error.message : String(error);
      return undefined;
    } finally {
      this.busy = false;
    }
  }
}

export const skillCards = new SkillCardsStore();
