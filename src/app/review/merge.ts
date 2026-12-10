import type { ReviewSeverity } from "../../../shared/review";
import type { ReviewFinding } from "../../../shared/review-run";
import { similarity, squash, wordSet } from "./text";

const SEVERITY_RANK: Record<ReviewSeverity, number> = { critical: 3, high: 2, medium: 1, low: 0 };
const VERIFICATION_RANK: Record<ReviewFinding["verification"], number> = {
  confirmed: 4,
  unresolved: 3,
  unverified: 2,
  duplicate: 1,
  refuted: 0,
};
const NEAR_LINES = 3;
const SAME_CAUSE = 0.45;
const SAME_CAUSE_WITH_QUOTE = 0.2;

function rank(finding: ReviewFinding): number {
  return (
    VERIFICATION_RANK[finding.verification] * 10_000 +
    SEVERITY_RANK[finding.severity] * 1000 +
    finding.confidence * 2 +
    (finding.anchored ? 1 : 0)
  );
}

function firstQuote(finding: ReviewFinding): string {
  return squash(finding.evidence.split("\n")[0] ?? "");
}

/** Same place and same root cause. Two different defects on one line stay separate. */
function sameCause(left: ReviewFinding, right: ReviewFinding): boolean {
  if (left.file !== right.file) return false;
  if (left.startLine > right.endLine + NEAR_LINES) return false;
  if (right.startLine > left.endLine + NEAR_LINES) return false;
  const words = similarity(
    wordSet(`${left.title} ${left.body}`),
    wordSet(`${right.title} ${right.body}`),
  );
  const quote = firstQuote(left);
  if (quote.length > 0 && quote === firstQuote(right)) return words >= SAME_CAUSE_WITH_QUOTE;
  return words >= SAME_CAUSE;
}

function absorb(survivor: ReviewFinding, other: ReviewFinding): void {
  const seen = new Set(survivor.sources.map((source) => `${source.reviewer}|${source.model}`));
  for (const source of other.sources) {
    const key = `${source.reviewer}|${source.model}`;
    if (seen.has(key)) continue;
    seen.add(key);
    survivor.sources.push(source);
  }
}

/** Display order: the worst and the surest first, then by place. */
export function orderFindings(findings: readonly ReviewFinding[]): ReviewFinding[] {
  return [...findings].sort(
    (left, right) =>
      rank(right) - rank(left) ||
      left.file.localeCompare(right.file) ||
      left.startLine - right.startLine,
  );
}

/**
 * Deduplicates after verification. Duplicates named by a verifier fold into their survivor;
 * the rest merge by place and root cause. Refuted findings never merge into live ones, so a
 * refuted source cannot raise the standing of a confirmed finding.
 */
export function mergeFindings(findings: readonly ReviewFinding[]): ReviewFinding[] {
  const pool = findings.map((finding) => ({ ...finding, sources: [...finding.sources] }));
  const byId = new Map(pool.map((finding) => [finding.id, finding]));
  const live: ReviewFinding[] = [];
  for (const finding of pool) {
    if (finding.verification !== "duplicate") {
      live.push(finding);
      continue;
    }
    const survivor = finding.duplicateOf ? byId.get(finding.duplicateOf) : undefined;
    if (!survivor || survivor === finding || survivor.verification === "duplicate") {
      finding.verification = "unresolved";
      live.push(finding);
      continue;
    }
    if (survivor.verification !== "refuted") absorb(survivor, finding);
  }
  const heads: ReviewFinding[] = [];
  for (const finding of orderFindings(live)) {
    const refuted = finding.verification === "refuted";
    const head = heads.find(
      (item) => (item.verification === "refuted") === refuted && sameCause(item, finding),
    );
    if (head) absorb(head, finding);
    else heads.push(finding);
  }
  return heads;
}
