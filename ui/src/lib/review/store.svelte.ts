import type {
  BuiltinLensId,
  ReviewLens,
  ReviewMode,
  ReviewModel,
  ReviewReply,
  ReviewStartInput,
  ReviewTarget,
  ReviewTriage,
} from "../../../../shared/review";
import { BUILTIN_LENSES } from "../../../../shared/review";
import type {
  ReviewOverview,
  ReviewRun,
  ReviewRunRef,
  ReviewSuggestions,
} from "../../../../shared/review-run";

export interface ReviewHost {
  request(command: Record<string, unknown>): Promise<ReviewReply>;
  openFile(path: string, line?: number): void;
  startFixChat(prompt: string): Promise<void>;
  language(): string;
}

const CUSTOM_LENSES_KEY = "flecten.review.customLenses.v1";

function loadCustomLenses(): Array<Extract<ReviewLens, { kind: "custom" }>> {
  try {
    const raw = localStorage.getItem(CUSTOM_LENSES_KEY);
    if (!raw) return [];
    const parsed = JSON.parse(raw);
    if (!Array.isArray(parsed)) return [];
    return parsed.filter(
      (item): item is Extract<ReviewLens, { kind: "custom" }> =>
        Boolean(item) &&
        typeof item === "object" &&
        item.kind === "custom" &&
        typeof item.id === "string" &&
        typeof item.title === "string" &&
        typeof item.instructions === "string",
    );
  } catch {
    return [];
  }
}

export class ReviewStore {
  overview = $state<ReviewOverview | null>(null);
  suggestions = $state<ReviewSuggestions | null>(null);
  runs = $state<ReviewRunRef[]>([]);
  activeRun = $state<ReviewRun | null>(null);
  busy = $state(false);
  error = $state("");

  target = $state<ReviewTarget>({ kind: "uncommitted" });
  selectedLenses = $state<BuiltinLensId[]>(["correctness", "security"]);
  customLenses = $state<Array<Extract<ReviewLens, { kind: "custom" }>>>(loadCustomLenses());
  selectedCustomIds = $state<string[]>([]);
  mode = $state<ReviewMode>("single");
  models = $state<ReviewModel[]>([]);
  note = $state("");
  rangeFrom = $state("HEAD~1");
  rangeTo = $state("HEAD");
  areaPaths = $state("");

  #host: ReviewHost;
  #poll: ReturnType<typeof setTimeout> | undefined;

  constructor(host: ReviewHost) {
    this.#host = host;
  }

  get allSelectedLenses(): ReviewLens[] {
    const builtin: ReviewLens[] = this.selectedLenses.map((id) => ({ kind: "builtin", id }));
    const custom: ReviewLens[] = this.customLenses.filter((l) =>
      this.selectedCustomIds.includes(l.id),
    );
    return [...builtin, ...custom];
  }

  toggleLens(id: BuiltinLensId): void {
    if (this.selectedLenses.includes(id)) {
      if (this.selectedLenses.length + this.selectedCustomIds.length <= 1) return;
      this.selectedLenses = this.selectedLenses.filter((item) => item !== id);
    } else {
      this.selectedLenses = [...this.selectedLenses, id];
    }
  }

  addCustomLens(title: string, instructions: string): void {
    const cleanTitle = title.trim();
    const cleanInstructions = instructions.trim();
    if (!cleanTitle || !cleanInstructions) return;
    const id = `custom_${Date.now().toString(36)}`;
    const next = [
      ...this.customLenses,
      { kind: "custom" as const, id, title: cleanTitle, instructions: cleanInstructions },
    ];
    this.customLenses = next;
    this.selectedCustomIds = [...this.selectedCustomIds, id];
    try {
      localStorage.setItem(CUSTOM_LENSES_KEY, JSON.stringify(next));
    } catch {
      // Ignore storage quota issues.
    }
  }

  async refresh(): Promise<void> {
    this.busy = true;
    this.error = "";
    try {
      const [ov, list] = await Promise.all([
        this.#host.request({ type: "review.overview" }),
        this.#host.request({ type: "review.list" }),
      ]);
      if (ov.overview) {
        this.overview = ov.overview;
        const firstReady = ov.overview.presets.find((p) => !p.issue);
        if (firstReady && this.target.kind === "uncommitted" && ov.overview.presets[0]?.issue) {
          this.target = { kind: firstReady.kind };
        }
        if (ov.overview.activeRunId) {
          await this.openRun(ov.overview.activeRunId);
        }
      }
      if (list.runs) this.runs = list.runs;
    } catch (err) {
      this.error = err instanceof Error ? err.message : String(err);
    } finally {
      this.busy = false;
    }
  }

  async requestSuggestions(): Promise<void> {
    this.error = "";
    try {
      const reply = await this.#host.request({
        type: "review.suggest",
        language: this.#host.language(),
      });
      if (reply.suggestions) this.suggestions = reply.suggestions;
    } catch (err) {
      this.error = err instanceof Error ? err.message : String(err);
    }
  }

  async start(): Promise<void> {
    const lenses = this.allSelectedLenses;
    if (lenses.length === 0) return;
    let target = this.target;
    if (target.kind === "range") {
      target = {
        kind: "range",
        from: this.rangeFrom.trim() || "HEAD~1",
        ...(this.rangeTo.trim() ? { to: this.rangeTo.trim() } : {}),
      };
    } else if (target.kind === "paths") {
      const paths = this.areaPaths
        .split(",")
        .map((s) => s.trim())
        .filter(Boolean);
      if (paths.length === 0) {
        target = { kind: "project" };
      } else {
        target = { kind: "paths", paths };
      }
    }
    this.busy = true;
    this.error = "";
    try {
      const payload: ReviewStartInput = {
        target,
        lenses,
        mode: this.mode,
        ...(this.models.length > 0 ? { models: this.models } : {}),
        ...(this.note.trim() ? { note: this.note.trim() } : {}),
        language: this.#host.language(),
      };
      const reply = await this.#host.request({ type: "review.start", ...payload });
      if (reply.run) {
        this.activeRun = reply.run;
        this.#schedulePoll(reply.run.id);
      }
      const list = await this.#host.request({ type: "review.list" });
      if (list.runs) this.runs = list.runs;
    } catch (err) {
      this.error = err instanceof Error ? err.message : String(err);
    } finally {
      this.busy = false;
    }
  }

  async openRun(id: string): Promise<void> {
    this.error = "";
    try {
      const reply = await this.#host.request({ type: "review.get", id });
      if (reply.run) {
        this.activeRun = reply.run;
        if (reply.run.status === "running") this.#schedulePoll(reply.run.id);
      }
    } catch (err) {
      this.error = err instanceof Error ? err.message : String(err);
    }
  }

  async stop(): Promise<void> {
    if (!this.activeRun) return;
    clearTimeout(this.#poll);
    try {
      const reply = await this.#host.request({ type: "review.stop", id: this.activeRun.id });
      if (reply.run) this.activeRun = reply.run;
    } catch (err) {
      this.error = err instanceof Error ? err.message : String(err);
    }
  }

  async triage(findingIds: string[], triage: ReviewTriage): Promise<void> {
    if (!this.activeRun || findingIds.length === 0) return;
    try {
      const reply = await this.#host.request({
        type: "review.triage",
        id: this.activeRun.id,
        findingIds,
        triage,
      });
      if (reply.run) this.activeRun = reply.run;
      if (reply.handoff) await this.#host.startFixChat(reply.handoff);
    } catch (err) {
      this.error = err instanceof Error ? err.message : String(err);
    }
  }

  async deleteRun(id: string): Promise<void> {
    try {
      const reply = await this.#host.request({ type: "review.delete", id });
      if (reply.runs) this.runs = reply.runs;
      if (this.activeRun?.id === id) this.activeRun = null;
    } catch (err) {
      this.error = err instanceof Error ? err.message : String(err);
    }
  }

  openFile(path: string, line?: number): void {
    this.#host.openFile(path, line);
  }

  dispose(): void {
    clearTimeout(this.#poll);
  }

  #schedulePoll(id: string): void {
    clearTimeout(this.#poll);
    this.#poll = setTimeout(() => {
      void this.#host
        .request({ type: "review.get", id })
        .then((reply) => {
          if (reply.run && this.activeRun?.id === id) {
            this.activeRun = reply.run;
            if (reply.run.status === "running") this.#schedulePoll(id);
            else {
              void this.#host.request({ type: "review.list" }).then((l) => {
                if (l.runs) this.runs = l.runs;
              });
            }
          }
        })
        .catch(() => undefined);
    }, 1500);
  }
}

export { BUILTIN_LENSES };
