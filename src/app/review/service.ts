import type {
  ReviewModel,
  ReviewReply,
  ReviewStartInput,
  ReviewSuggestInput,
  ReviewTriageInput,
} from "../../../shared/review";
import type { ReviewRun, ReviewSuggestions } from "../../../shared/review-run";
import { newId } from "../../util/ids";
import { buildFixHandoffPrompt } from "./prompts";
import { buildReviewOverview } from "./resolve";
import { executeReviewRun, type ReviewRunnerDeps, runScopeSuggestions } from "./runner";
import {
  deleteReviewRun,
  listReviewRuns,
  loadReviewRun,
  nextRoundForTarget,
  rememberDismissals,
  saveReviewRun,
} from "./storage";

export interface ReviewService {
  overview(): Promise<ReviewReply>;
  suggest(input: ReviewSuggestInput): Promise<ReviewReply>;
  start(input: ReviewStartInput): Promise<ReviewReply>;
  get(id: string): Promise<ReviewReply>;
  stop(id: string): Promise<ReviewReply>;
  list(): Promise<ReviewReply>;
  triage(input: ReviewTriageInput): Promise<ReviewReply>;
  delete(id: string): Promise<ReviewReply>;
  dispose(): Promise<void>;
}

function defaultModel(deps: ReviewRunnerDeps): ReviewModel {
  const cfg = deps.config();
  return { provider: cfg.provider, model: cfg.model };
}

export function reviewService(deps: ReviewRunnerDeps): ReviewService {
  const activeRuns = new Map<
    string,
    { run: ReviewRun; controller: AbortController; done: Promise<void> }
  >();
  let suggestions: ReviewSuggestions | undefined;
  let suggestController: AbortController | undefined;

  return {
    async overview(): Promise<ReviewReply> {
      const activeRunId = [...activeRuns.keys()][0];
      const overview = await buildReviewOverview(deps.cwd, deps.sessions, activeRunId);
      return { overview };
    },

    async suggest(input: ReviewSuggestInput): Promise<ReviewReply> {
      if (suggestions?.status === "running") return { suggestions };
      suggestController?.abort();
      const controller = new AbortController();
      suggestController = controller;
      suggestions = { status: "running", areas: [], lenses: [], sessions: [] };
      const model = input.model ?? defaultModel(deps);
      void runScopeSuggestions(deps, model, input.language, controller.signal)
        .then((next) => {
          if (!controller.signal.aborted) suggestions = next;
        })
        .catch((err) => {
          if (!controller.signal.aborted) {
            suggestions = {
              status: "failed",
              areas: [],
              lenses: [],
              sessions: [],
              error: err instanceof Error ? err.message : String(err),
            };
          }
        });
      return { suggestions };
    },

    async start(input: ReviewStartInput): Promise<ReviewReply> {
      const models = input.models && input.models.length > 0 ? input.models : [defaultModel(deps)];
      const cleanId = newId("rv")
        .toLowerCase()
        .split("")
        .filter((c) => (c >= "a" && c <= "z") || (c >= "0" && c <= "9") || c === "_" || c === "-")
        .join("");
      const id = cleanId.startsWith("rv_") ? cleanId : `rv_${cleanId}`;
      const round = await nextRoundForTarget(deps.cwd, input.target);
      const run: ReviewRun = {
        id,
        createdAt: new Date().toISOString(),
        status: "running",
        stage: "scope",
        target: input.target,
        lenses: input.lenses,
        mode: input.mode,
        models,
        ...(input.note ? { note: input.note } : {}),
        ...(input.language ? { language: input.language } : {}),
        round,
        jobs: [],
        findings: [],
        coverage: {
          total: 0,
          reviewed: 0,
          unreviewed: [],
          unreviewedCount: 0,
          skipped: [],
          skippedCount: 0,
        },
        notes: [],
        incomplete: false,
        usage: { input: 0, output: 0 },
      };
      await saveReviewRun(deps.cwd, run);
      const controller = new AbortController();
      const done = executeReviewRun(deps, run, controller.signal).finally(() => {
        activeRuns.delete(id);
      });
      activeRuns.set(id, { run, controller, done });
      return { run: { ...run } };
    },

    async get(id: string): Promise<ReviewReply> {
      const live = activeRuns.get(id);
      if (live) return { run: { ...live.run } };
      const saved = await loadReviewRun(deps.cwd, id);
      if (!saved) throw new Error(`Review run "${id}" was not found.`);
      return { run: saved };
    },

    async stop(id: string): Promise<ReviewReply> {
      const live = activeRuns.get(id);
      if (live) {
        live.controller.abort();
        await live.done;
        return { run: { ...live.run } };
      }
      const saved = await loadReviewRun(deps.cwd, id);
      if (!saved) throw new Error(`Review run "${id}" was not found.`);
      return { run: saved };
    },

    async list(): Promise<ReviewReply> {
      const runs = await listReviewRuns(deps.cwd);
      return { runs };
    },

    async triage(input: ReviewTriageInput): Promise<ReviewReply> {
      const live = activeRuns.get(input.id);
      const run = live?.run ?? (await loadReviewRun(deps.cwd, input.id));
      if (!run) throw new Error(`Review run "${input.id}" was not found.`);
      const wanted = new Set(input.findingIds);
      const selected = run.findings.filter((f) => wanted.has(f.id));
      for (const finding of selected) finding.triage = input.triage;
      if (input.triage === "intended") {
        await rememberDismissals(
          deps.cwd,
          selected.map((f) => ({ file: f.file, title: f.title })),
        );
      }
      await saveReviewRun(deps.cwd, run);
      const handoff =
        input.triage === "fixing" && selected.length > 0
          ? await buildFixHandoffPrompt(selected)
          : undefined;
      return { run: { ...run }, ...(handoff ? { handoff } : {}) };
    },

    async delete(id: string): Promise<ReviewReply> {
      const live = activeRuns.get(id);
      if (live) {
        live.controller.abort();
        await live.done;
      }
      await deleteReviewRun(deps.cwd, id);
      return { runs: await listReviewRuns(deps.cwd) };
    },

    async dispose(): Promise<void> {
      suggestController?.abort();
      for (const entry of activeRuns.values()) entry.controller.abort();
      await Promise.all([...activeRuns.values()].map((e) => e.done));
      activeRuns.clear();
    },
  };
}
