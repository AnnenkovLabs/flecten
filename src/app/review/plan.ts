import type { ReviewLens, ReviewMode, ReviewModel } from "../../../shared/review";
import {
  REVIEW_MAX_VERIFIERS,
  REVIEW_VERIFY_BATCH,
  reviewPlanSize,
} from "../../../shared/review-plan";
import type { ReviewFinding } from "../../../shared/review-run";
import { orderFindings } from "./merge";
import type { ScopeFile } from "./scope";

export interface ReviewerPlan {
  id: string;
  /** `single` covers every lens alone. `panel` is one specialist among several. */
  stance: "single" | "panel";
  lenses: ReviewLens[];
  model: ReviewModel;
  shard: number;
  shards: number;
  files: ScopeFile[];
}

export interface VerifierPlan {
  id: string;
  model: ReviewModel;
  findings: ReviewFinding[];
}

const ADVERSARIAL: ReviewLens = { kind: "builtin", id: "adversarial" };

/** The name a model goes by in jobs and finding sources. */
export function modelKey(model: ReviewModel): string {
  return `${model.provider}/${model.model}`;
}

/** Splits files into at most `shards` runs of neighbours, so one directory stays together. */
export function shardFiles<T>(files: readonly T[], shards: number): T[][] {
  const size = Math.max(1, Math.ceil(files.length / Math.max(1, shards)));
  const parts: T[][] = [];
  for (let at = 0; at < files.length; at += size) parts.push(files.slice(at, at + size));
  return parts.length > 0 ? parts : [[]];
}

/** Turns mode, lenses, models and files into reviewer assignments. */
export function planReviewers(
  mode: ReviewMode,
  lenses: readonly ReviewLens[],
  models: readonly ReviewModel[],
  files: readonly ScopeFile[],
): ReviewerPlan[] {
  const first = models[0];
  if (!first || lenses.length === 0) return [];
  if (mode === "single") {
    return [
      {
        id: "r1",
        stance: "single",
        lenses: [...lenses],
        model: first,
        shard: 0,
        shards: 1,
        files: [...files],
      },
    ];
  }
  if (mode === "panel") {
    return lenses.map((lens, index) => ({
      id: `r${index + 1}`,
      stance: "panel",
      lenses: [lens],
      model: models[index % models.length] ?? first,
      shard: 0,
      shards: 1,
      files: [...files],
    }));
  }
  const adversarial = lenses.some((lens) => lens.kind === "builtin" && lens.id === "adversarial");
  const size = reviewPlanSize("swarm", lenses.length, models.length, files.length, adversarial);
  const parts = shardFiles(files, size.shards);
  const plans: ReviewerPlan[] = [];
  const add = (lens: ReviewLens, model: ReviewModel, shard: number, part: ScopeFile[]): void => {
    plans.push({
      id: `r${plans.length + 1}`,
      stance: "panel",
      lenses: [lens],
      model,
      shard,
      shards: parts.length,
      files: part,
    });
  };
  for (let shard = 0; shard < parts.length; shard += 1) {
    const part = parts[shard] ?? [];
    for (const lens of lenses) {
      for (const model of models) add(lens, model, shard, part);
    }
    // The challenger is part of the swarm even when the user did not pick the lens.
    if (!adversarial) add(ADVERSARIAL, models[shard % models.length] ?? first, shard, part);
  }
  return plans;
}

/**
 * Batches candidates for verification. A candidate goes to a model that did not raise it when
 * there is one. The most important candidates are verified first; what does not fit into
 * REVIEW_MAX_VERIFIERS batches is returned in `left` and stays unverified.
 */
export function planVerifiers(
  findings: readonly ReviewFinding[],
  models: readonly ReviewModel[],
): { plans: VerifierPlan[]; left: ReviewFinding[] } {
  const first = models[0];
  if (!first) return { plans: [], left: [...findings] };
  const ordered = orderFindings(findings);
  const capacity = REVIEW_MAX_VERIFIERS * REVIEW_VERIFY_BATCH;
  const taken = ordered.slice(0, capacity);
  const groups = new Map<string, { model: ReviewModel; findings: ReviewFinding[] }>();
  for (const finding of taken) {
    const raised = new Set(finding.sources.map((source) => source.model));
    const model = models.find((item) => !raised.has(modelKey(item))) ?? first;
    const key = modelKey(model);
    const group = groups.get(key) ?? { model, findings: [] };
    group.findings.push(finding);
    groups.set(key, group);
  }
  const plans: VerifierPlan[] = [];
  const left = ordered.slice(capacity);
  for (const group of groups.values()) {
    // Candidates of one file share a batch, so the verifier reads the file once.
    const sorted = [...group.findings].sort(
      (a, b) => a.file.localeCompare(b.file) || a.startLine - b.startLine,
    );
    for (let at = 0; at < sorted.length; at += REVIEW_VERIFY_BATCH) {
      const batch = sorted.slice(at, at + REVIEW_VERIFY_BATCH);
      if (plans.length >= REVIEW_MAX_VERIFIERS) left.push(...batch);
      else plans.push({ id: `v${plans.length + 1}`, model: group.model, findings: batch });
    }
  }
  return { plans, left };
}
