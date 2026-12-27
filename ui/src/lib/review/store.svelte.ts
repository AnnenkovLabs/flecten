import type { ReviewReply, ReviewStartInput, ReviewTriage } from "../../../../shared/review";
import { findingStanding } from "../../../../shared/review-findings";
import { type ReviewPlanSize, reviewPlanSize } from "../../../../shared/review-plan";
import type {
  ReviewFinding,
  ReviewOverview,
  ReviewRun,
  ReviewRunRef,
  ReviewSuggestions,
} from "../../../../shared/review-run";
import { ReviewForm } from "./form.svelte";
import { type StartIssue, suggestionsStale } from "./setup";

export interface ReviewHost {
  request(command: Record<string, unknown>): Promise<ReviewReply>;
  openFile(path: string, line?: number): void;
  startFixChat(prompt: string): Promise<void>;
  language(): string;
}

/** A run that stops answering is given up after this many polls in a row. */
const MAX_MISSES = 3;

function message(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

export class ReviewStore {
  overview = $state<ReviewOverview | null>(null);
  suggestions = $state<ReviewSuggestions | null>(null);
  runs = $state<ReviewRunRef[]>([]);
  /** The run on screen. */
  activeRun = $state<ReviewRun | null>(null);
  /** The run the engine is working on: one project runs one review at a time. */
  runningId = $state<string | null>(null);
  busy = $state(false);
  error = $state("");
  form = $state.raw(new ReviewForm());

  /** The tab is opening: suggestions are not known yet, so their places wait for them. */
  #opening = $state(true);
  #host: ReviewHost;
  #pollMs: number;
  #runTimer: ReturnType<typeof setTimeout> | undefined;
  #suggestTimer: ReturnType<typeof setTimeout> | undefined;
  #misses = 0;
  #project: string | null = null;

  constructor(host: ReviewHost, pollMs = 1500) {
    this.#host = host;
    this.#pollMs = pollMs;
  }

  /** The agents the chosen mode would start, counted by the function the engine plans with. */
  get plan(): ReviewPlanSize {
    const form = this.form;
    return reviewPlanSize(
      form.mode,
      form.lenses.length,
      form.models.length,
      form.files(this.overview),
      form.selectedLenses.includes("adversarial"),
    );
  }

  /** Why a review cannot start right now. */
  get startIssue(): StartIssue | null {
    return this.runningId ? "running" : this.form.issue(this.overview);
  }

  /** The agent is working on suggestions, or the tab is opening and will ask for them. */
  get generating(): boolean {
    return this.suggestions ? this.suggestions.status === "running" : this.#opening;
  }

  /** Confirmed findings nobody has dealt with yet. */
  get fixable(): string[] {
    const run = this.activeRun;
    const ids: string[] = [];
    for (const finding of run?.findings ?? []) {
      const open = finding.triage === "open";
      if (run && open && findingStanding(finding, run.mode) === "finding") ids.push(finding.id);
    }
    return ids;
  }

  /** The tab shows one project: what it held about another one goes before it opens. */
  async openFor(project: string): Promise<void> {
    if (this.#project !== null && this.#project !== project) this.#forgetProject();
    this.#project = project;
    await this.open();
  }

  /**
   * Opening the tab: loads what can be reviewed, puts a running review on screen, and asks for
   * suggestions on its own when the stored ones are missing or out of date.
   */
  async open(): Promise<void> {
    this.#opening = true;
    try {
      await this.refresh(true);
      if (suggestionsStale(this.suggestions, this.overview, Date.now())) await this.suggest();
    } finally {
      this.#opening = false;
    }
  }

  /** Loads the overview and the history. `openActive` also puts a running review on screen. */
  async refresh(openActive = false): Promise<void> {
    this.busy = true;
    this.error = "";
    try {
      const [state, list] = await Promise.all([
        this.#host.request({ type: "review.overview" }),
        this.#host.request({ type: "review.list" }),
      ]);
      this.#applyOverview(state);
      if (list.runs) this.runs = list.runs;
      const running = this.runningId;
      if (openActive && running && !this.activeRun) await this.openRun(running);
    } catch (error) {
      this.error = message(error);
    } finally {
      this.busy = false;
    }
  }

  /** Asks the agent for areas, lenses and sessions worth a review. The answer is polled. */
  async suggest(): Promise<void> {
    this.error = "";
    const model = this.form.models[0];
    try {
      const reply = await this.#host.request({
        type: "review.suggest",
        language: this.#host.language(),
        ...(model ? { model: { ...model } } : {}),
      });
      if (reply.suggestions) this.#applySuggestions(reply.suggestions);
    } catch (error) {
      this.error = message(error);
    }
  }

  async start(): Promise<void> {
    const form = this.form;
    const target = form.target;
    if (!target || this.startIssue || this.busy) return;
    const note = form.note.trim();
    const input: ReviewStartInput = {
      target,
      lenses: form.lenses,
      mode: form.mode,
      language: this.#host.language(),
      ...(form.models.length > 0 ? { models: form.models.map((model) => ({ ...model })) } : {}),
      ...(note ? { note } : {}),
    };
    this.busy = true;
    this.error = "";
    try {
      const run = (await this.#host.request({ type: "review.start", ...input })).run;
      if (run) {
        this.activeRun = run;
        if (run.status === "running") this.#watch(run.id);
      }
      await this.#loadRuns();
    } catch (error) {
      this.error = message(error);
    } finally {
      this.busy = false;
    }
  }

  async stop(): Promise<void> {
    const id = this.runningId;
    if (!id) return;
    this.error = "";
    try {
      const reply = await this.#host.request({ type: "review.stop", id });
      this.#settle(id, reply.run);
      await this.refresh();
    } catch (error) {
      this.error = message(error);
    }
  }

  async openRun(id: string): Promise<void> {
    this.error = "";
    try {
      const run = (await this.#host.request({ type: "review.get", id })).run;
      if (!run) return;
      this.activeRun = run;
      if (run.status === "running" && this.runningId !== id) this.#watch(id);
    } catch (error) {
      this.error = message(error);
    }
  }

  /** Back to the history. A running review keeps running and stays watched. */
  closeRun(): void {
    this.activeRun = null;
  }

  async triage(findingIds: readonly string[], triage: ReviewTriage): Promise<void> {
    const id = this.activeRun?.id;
    if (!id || findingIds.length === 0) return;
    this.error = "";
    const before = (this.activeRun?.findings ?? []).filter((item) => findingIds.includes(item.id));
    try {
      const reply = await this.#host.request({
        type: "review.triage",
        id,
        findingIds: [...findingIds],
        triage,
      });
      if (reply.run && this.activeRun?.id === id) this.activeRun = reply.run;
      if (reply.handoff) await this.#startFix(id, reply.handoff, before);
      await this.#loadRuns();
    } catch (error) {
      this.error = message(error);
    }
  }

  /** A chat that did not start fixes nothing: the findings go back to what they were. */
  async #startFix(id: string, prompt: string, before: ReviewFinding[]): Promise<void> {
    try {
      await this.#host.startFixChat(prompt);
    } catch (error) {
      for (const triage of new Set(before.map((item) => item.triage))) {
        const findingIds = before.filter((item) => item.triage === triage).map((item) => item.id);
        const reply = await this.#host.request({ type: "review.triage", id, findingIds, triage });
        if (reply.run && this.activeRun?.id === id) this.activeRun = reply.run;
      }
      throw error;
    }
  }

  /** Takes back an "intended" decision, so reviews can raise the point again. */
  async forget(file: string, title: string): Promise<void> {
    this.error = "";
    try {
      this.#applyOverview(await this.#host.request({ type: "review.forget", file, title }));
    } catch (error) {
      this.error = message(error);
    }
  }

  /** Stops the agent that is suggesting scopes. */
  async stopSuggesting(): Promise<void> {
    this.error = "";
    try {
      const reply = await this.#host.request({ type: "review.unsuggest" });
      clearTimeout(this.#suggestTimer);
      this.suggestions = reply.suggestions ?? null;
    } catch (error) {
      this.error = message(error);
    }
  }

  async deleteRun(id: string): Promise<void> {
    this.error = "";
    try {
      const reply = await this.#host.request({ type: "review.delete", id });
      if (reply.runs) this.runs = reply.runs;
      this.#settle(id, undefined);
      if (this.activeRun?.id === id) this.activeRun = null;
    } catch (error) {
      this.error = message(error);
    }
  }

  openFile(path: string, line?: number): void {
    this.#host.openFile(path, line);
  }

  dispose(): void {
    clearTimeout(this.#runTimer);
    clearTimeout(this.#suggestTimer);
  }

  #forgetProject(): void {
    this.dispose();
    const { mode, models, selectedLenses } = this.form;
    this.form = Object.assign(new ReviewForm(), { mode, models, selectedLenses });
    this.overview = null;
    this.suggestions = null;
    this.runs = [];
    this.activeRun = null;
    this.runningId = null;
    this.error = "";
    this.#misses = 0;
  }

  async #loadRuns(): Promise<void> {
    const list = await this.#host.request({ type: "review.list" });
    if (list.runs) this.runs = list.runs;
  }

  #applyOverview(reply: ReviewReply): void {
    if (reply.suggestions) this.#applySuggestions(reply.suggestions);
    const overview = reply.overview;
    if (!overview) return;
    this.overview = overview;
    const active = overview.activeRunId;
    if (active && active !== this.runningId) this.#watch(active);
    this.form.settle(overview);
    if (this.suggestions) this.form.settleSuggestions(this.suggestions);
  }

  #applySuggestions(suggestions: ReviewSuggestions): void {
    this.suggestions = suggestions;
    this.form.settleSuggestions(suggestions);
    clearTimeout(this.#suggestTimer);
    if (suggestions.status !== "running") return;
    this.#suggestTimer = setTimeout(() => {
      void this.#pollSuggestions();
    }, this.#pollMs);
  }

  async #pollSuggestions(): Promise<void> {
    try {
      const reply = await this.#host.request({ type: "review.overview" });
      // No suggestions in the answer means the agent restarted and forgot the request.
      if (!reply.suggestions) this.suggestions = null;
      this.#applyOverview(reply);
    } catch (error) {
      this.suggestions = null;
      this.error = message(error);
    }
  }

  #watch(id: string): void {
    this.runningId = id;
    clearTimeout(this.#runTimer);
    this.#runTimer = setTimeout(() => {
      void this.#pollRun(id);
    }, this.#pollMs);
  }

  async #pollRun(id: string): Promise<void> {
    let run: ReviewRun | undefined;
    try {
      run = (await this.#host.request({ type: "review.get", id })).run;
    } catch (error) {
      this.error = message(error);
    }
    if (this.runningId !== id) return;
    this.#misses = run ? 0 : this.#misses + 1;
    if (run && this.activeRun?.id === id) this.activeRun = run;
    const settled = run ? run.status !== "running" : this.#misses >= MAX_MISSES;
    if (!settled) {
      this.#watch(id);
      return;
    }
    this.#settle(id, undefined);
    this.#misses = 0;
    await this.refresh();
  }

  #settle(id: string, run: ReviewRun | undefined): void {
    if (this.runningId === id) {
      this.runningId = null;
      clearTimeout(this.#runTimer);
    }
    if (run && this.activeRun?.id === id) this.activeRun = run;
  }
}
