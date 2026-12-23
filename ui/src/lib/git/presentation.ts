import type { GitStatus, Pull } from "../../../../shared/git";
import { formatNumber } from "../format";
import { t } from "../i18n.svelte";
import type { IconName } from "../icons";

export interface GitMark {
  icon: IconName;
  tone: "success" | "warning" | "danger" | "muted" | "accent";
  label: string;
}

/** The one mapping from a pull request's state to how it looks. */
export function pullState(pull: Pick<Pull, "state" | "draft">): GitMark {
  if (pull.state === "merged") return { icon: "merge", tone: "accent", label: t("Merged") };
  if (pull.state === "closed") return { icon: "pull-closed", tone: "danger", label: t("Closed") };
  if (pull.draft) return { icon: "pull-draft", tone: "muted", label: t("Draft") };
  return { icon: "pull", tone: "success", label: t("Pull request open") };
}

export function checksState(pull: Pick<Pull, "checks">): GitMark {
  switch (pull.checks) {
    case "passing":
      return { icon: "check", tone: "success", label: t("Checks passed") };
    case "failing":
      return { icon: "x", tone: "danger", label: t("Checks failed") };
    case "pending":
      return { icon: "clock", tone: "warning", label: t("Checks running") };
    case "none":
      return { icon: "circle", tone: "muted", label: t("No checks") };
  }
}

/** Colour of a mark's icon or word. Always used next to text. */
export const TONE_COLOR: Record<GitMark["tone"], string> = {
  success: "var(--success)",
  warning: "var(--warning)",
  danger: "var(--error)",
  muted: "var(--muted)",
  accent: "var(--primary)",
};

/** How far the branch is from its remote and how much is not committed, in one short line. */
export function branchSummary(
  status: Pick<GitStatus, "ahead" | "behind" | "insertions" | "deletions">,
): string {
  const { ahead, behind, insertions, deletions } = status;
  return [
    ahead ? `↑${formatNumber(ahead)}` : "",
    behind ? `↓${formatNumber(behind)}` : "",
    insertions || deletions ? `+${formatNumber(insertions)} −${formatNumber(deletions)}` : "",
  ]
    .filter(Boolean)
    .join(" ");
}
