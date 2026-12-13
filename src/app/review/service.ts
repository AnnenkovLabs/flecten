import type {
  ReviewModel,
  ReviewReply,
  ReviewStartInput,
  ReviewSuggestInput,
  ReviewTriageInput,
} from "../../../shared/review";
import { scoreFindings } from "../../../shared/review-findings";
import type { ReviewRun, ReviewSuggestions } from "../../../shared/review-run";
import { newId } from "../../util/ids";
import { redact } from "../../util/redact";
import type { ReviewRunnerDeps } from "./agents";
import { buildReviewOverview } from "./overview";
import { modelKey } from "./plan";
import { buildFixHandoffPrompt } from "./prompts";
import { executeReviewRun } from "./runner";
import { SessionFactsReader } from "./sessions";
import {
  deleteReviewRun,
  forgetDismissals,
  listReviewRuns,
  loadReviewRun,
  loadSuggestions,
  nextRoundForTarget,
  pruneReviewRuns,
  rememberDismissals,
  saveReviewRun,
  saveSuggestions,
  toRunRef,
} from "./storage";
import { runScopeSuggestions } from "./suggest";

export interface ReviewService {
  busy(): boolean;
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

interface ActiveRun {
  run: ReviewRun;
  controller: AbortController;
  done: Promise<void>;
}

function uniqueModels(
  models: readonly ReviewModel[] | undefined,
  fallback: ReviewModel,
): ReviewModel[] {
  const unique = new Map<string, ReviewModel>();
  for (const model of models ?? []) unique.set(modelKey(model), model);
  return unique.size > 0 ? [...unique.values()] : [fallback];
}

function newRun(input: ReviewStartInput, models: ReviewModel[], round: number): ReviewRun {
  // A described scope is the user's own instruction, so reviewers read it as the note.
  const described = input.target.kind === "brief" ? input.target.text : "";
  const note = input.note?.trim() || described.trim();
  return {
    id: newId("rv"),
    createdAt: new Date().toISOString(),
    status: "running",
    stage: "scope",
    target: input.target,
    lenses: input.lenses,
    mode: input.mode,
    models,
    ...(note ? { note } : {}),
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
}

/** The review service of one project: one run at a time, history and decisions on disk. */
export function reviewService(deps: ReviewRunnerDeps): ReviewService {
  const reader = new SessionFactsReader(deps.cwd, deps.sessions);
  let active: ActiveRun | undefined;
  let starting = false;
  let suggestions: ReviewSuggestions | undefined;
  let suggestionsRead = false;
  let suggesting: AbortController | undefined;

  const defaultModel = (): ReviewModel => {
    const config = deps.config();
    return { provider: config.provider, model: config.model };
  };

  const currentSuggestions = async (): Promise<ReviewSuggestions | undefined> => {
    if (!suggestionsRead) {
      suggestionsRead = true;
      const stored = await loadSuggestions(deps.cwd);
      suggestions ??= stored;
    }
    return suggestions;
  };

  /** A stored run that says `running` while nothing runs was cut off by a restart. */
  const settle = async (run: ReviewRun): Promise<ReviewRun> => {
    if (run.status !== "running" || active?.run.id === run.id) return run;
    run.status = "stopped";
    run.stage = "done";
    run.incomplete = true;
    run.finishedAt = new Date().toISOString();
    run.notes.push({ code: "interrupted" });
    for (const job of run.jobs) {
      if (job.status === "queued" || job.status === "running") job.status = "stopped";
    }
    await saveReviewRun(deps.cwd, run).catch(() => undefined);
    return run;
  };

  const find = async (id: string): Promise<ReviewRun> => {
    if (active?.run.id === id) return active.run;
    const stored = await loadReviewRun(deps.cwd, id);
    if (!stored) throw new Error(`Review run "${id}" was not found.`);
    return settle(stored);
  };

  const halt = async (id: string): Promise<void> => {
    if (active?.run.id !== id) return;
    active.controller.abort();
    await active.done;
  };

  return {
    busy: () => starting || Boolean(active || suggesting),
    async overview(): Promise<ReviewReply> {
      const [overview, current] = await Promise.all([
        buildReviewOverview(deps.cwd, reader, active?.run.id),
        currentSuggestions(),
      ]);
      return { overview, ...(current ? { suggestions: current } : {}) };
    },

    /** Starts scope suggestions in the background. The interface polls `overview` for them. */
    async suggest(input: ReviewSuggestInput): Promise<ReviewReply> {
      const previous = await currentSuggestions();
      if (suggesting) return { suggestions };
      const controller = new AbortController();
      suggesting = controller;
      const kept = {
        areas: previous?.areas ?? [],
        lenses: previous?.lenses ?? [],
        sessions: previous?.sessions ?? [],
      };
      suggestions = { ...kept, status: "running" };
      const model = input.model ?? defaultModel();
      void runScopeSuggestions(deps, reader, model, input.language, controller.signal)
        .catch((error): ReviewSuggestions => {
          const message = error instanceof Error ? error.message : String(error);
          return { ...kept, status: "failed", error: redact(message).slice(0, 400) };
        })
        .then(async (next) => {
          if (suggesting !== controller) return;
          if (next.status === "ready") await saveSuggestions(deps.cwd, next).catch(() => undefined);
          if (suggesting !== controller) return;
          suggesting = undefined;
          suggestions = next;
        });
      return { suggestions };
    },

    async start(input: ReviewStartInput): Promise<ReviewReply> {
      if (active || starting) {
        throw new Error("A review is already running. Stop it or wait until it finishes.");
      }
      starting = true;
      try {
        const round = await nextRoundForTarget(deps.cwd, input.target);
        const run = newRun(input, uniqueModels(input.models, defaultModel()), round);
        await saveReviewRun(deps.cwd, run);
        const controller = new AbortController();
        const done = executeReviewRun(deps, reader, run, controller.signal).finally(() => {
          if (active?.run === run) active = undefined;
          void pruneReviewRuns(deps.cwd).catch(() => undefined);
        });
        active = { run, controller, done };
        return { run: { ...run } };
      } finally {
        starting = false;
      }
    },

    async get(id: string): Promise<ReviewReply> {
      return { run: { ...(await find(id)) } };
    },

    async stop(id: string): Promise<ReviewReply> {
      await halt(id);
      return { run: { ...(await find(id)) } };
    },

    async list(): Promise<ReviewReply> {
      const refs = await listReviewRuns(deps.cwd);
      const runs = await Promise.all(
        refs.map(async (ref) => {
          if (ref.status !== "running" || ref.id === active?.run.id) return ref;
          const stored = await loadReviewRun(deps.cwd, ref.id);
          return stored ? toRunRef(await settle(stored)) : ref;
        }),
      );
      return { runs };
    },

    async triage(input: ReviewTriageInput): Promise<ReviewReply> {
      const run = await find(input.id);
      const wanted = new Set(input.findingIds);
      const selected = run.findings.filter((finding) => wanted.has(finding.id));
      const reopened = selected.filter(
        (finding) => finding.triage === "intended" && input.triage !== "intended",
      );
      for (const finding of selected) finding.triage = input.triage;
      if (input.triage === "intended") await rememberDismissals(deps.cwd, selected);
      await forgetDismissals(deps.cwd, reopened);
      if (run.status !== "running") {
        // A dismissed finding no longer counts, so the numbers follow the triage.
        const scored = scoreFindings(run.findings, run.mode);
        run.score = scored.score;
        run.verdict = scored.verdict;
      }
      await saveReviewRun(deps.cwd, run);
      const fixing = input.triage === "fixing" && selected.length > 0;
      return { run: { ...run }, ...(fixing ? { handoff: buildFixHandoffPrompt(selected) } : {}) };
    },

    async delete(id: string): Promise<ReviewReply> {
      await halt(id);
      await deleteReviewRun(deps.cwd, id);
      return { runs: await listReviewRuns(deps.cwd) };
    },

    async dispose(): Promise<void> {
      suggesting?.abort();
      suggesting = undefined;
      active?.controller.abort();
      await active?.done;
    },
  };
}
