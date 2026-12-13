import type { TaskAttentionKind, TaskProgress } from "../../../../shared/task-progress";
import type { MessageKey } from "../i18n/catalogs";
import { t } from "../i18n.svelte";

const attentionLabels: Record<TaskAttentionKind, MessageKey> = {
  approval: "Awaiting approval",
  question: "Waiting for your answer",
  retrying: "Retrying request",
  check_failed: "Check failed",
  failing: "Repeated errors",
  looping: "Repeating actions",
  repairing: "Fixing errors",
  revising: "Revising result",
};

const units: Record<NonNullable<TaskProgress["detail"]>["unit"], MessageKey> = {
  criteria: "Criteria",
  steps: "Steps",
  files: "Files",
  rounds: "Work cycles",
  gates: "Checks",
};

export function progressLabel(p: TaskProgress): string {
  switch (p.status) {
    case "complete":
      return t("Result verified");
    case "unverified":
      return t("Completion unconfirmed");
    case "failed":
      return t("Failed");
    case "stopped":
      return t("Stopped");
  }
  if (p.attention) return t(attentionLabels[p.attention.kind]);
  if (p.status === "waiting") return t("Awaiting a decision");
  if (p.phase === "reviewing") return t("Reviewing result");
  return p.step || t("In progress");
}

export function progressCount(detail: TaskProgress["detail"]) {
  if (!detail || (!detail.done && !detail.total)) return undefined;
  const count = detail.total ? `${detail.done}/${detail.total}` : detail.done;
  return { label: t(units[detail.unit]), count };
}

export function progressTime(ms: number): string {
  const seconds = Math.ceil(ms / 1000);
  const minutes = Math.floor(seconds / 60);
  const rest = seconds % 60;
  if (!minutes) return t("{0} sec", [seconds]);
  return t("{0} min{1}", [minutes, rest ? t(" {0} s", [rest]) : ""]);
}

export function remainingTime(eta: { lowMs: number; highMs: number }): string {
  const high = progressTime(eta.highMs);
  const low = progressTime(eta.lowMs);
  return low === high ? high : eta.lowMs <= 0 ? `≤ ${high}` : `${low} – ${high}`;
}
