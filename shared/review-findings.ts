import type { ReviewMode, ReviewSeverity } from "./review";
import type { ReviewFinding, ReviewVerdict } from "./review-run";

export const SEVERITY_POINTS: Record<ReviewSeverity, number> = {
  critical: 40,
  high: 15,
  medium: 5,
  low: 1,
};

export type FindingStanding = "finding" | "question" | "weak" | "refuted" | "dismissed";

/** Where a finding is shown. Code decides it from verification, confidence and triage. */
export function findingStanding(finding: ReviewFinding, mode: ReviewMode): FindingStanding {
  if (finding.triage === "wrong" || finding.triage === "intended" || finding.triage === "later") {
    return "dismissed";
  }
  if (finding.verification === "refuted") return "refuted";
  if (finding.verification === "confirmed") return "finding";
  if (finding.verification === "unresolved" || finding.verification === "duplicate") {
    return "question";
  }
  const serious = finding.severity === "critical" || finding.severity === "high";
  if (mode === "single") {
    if (finding.confidence >= 75) return "finding";
    return finding.confidence >= 50 && serious ? "question" : "weak";
  }
  return finding.confidence >= 50 ? "question" : "weak";
}

/** Different models raised it independently: the only agreement that raises standing. */
export function crossModel(finding: ReviewFinding): boolean {
  return new Set(finding.sources.map((source) => source.model)).size > 1;
}

/** The same findings always produce the same score and verdict. Models never compute them. */
export function scoreFindings(
  findings: readonly ReviewFinding[],
  mode: ReviewMode,
): { score: number; verdict: ReviewVerdict } {
  let cost = 0;
  let verdict: ReviewVerdict = "clean";
  for (const finding of findings) {
    const standing = findingStanding(finding, mode);
    if (standing !== "finding" && standing !== "question") continue;
    const weight = (finding.confidence / 100) * (crossModel(finding) ? 1.2 : 1);
    cost += SEVERITY_POINTS[finding.severity] * weight * (standing === "question" ? 0.5 : 1);
    if (standing !== "finding") continue;
    if (finding.severity === "critical") verdict = "blocking";
    else if (finding.severity === "high" && verdict !== "blocking") verdict = "attention";
    else if (verdict === "clean") verdict = "minor";
  }
  return { score: Math.max(0, Math.round(100 - cost)), verdict };
}
