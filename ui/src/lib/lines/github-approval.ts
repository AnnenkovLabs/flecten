import type { AgentPendingApproval } from "../agent-types";
import { t } from "../i18n.svelte";

/** What each GitHub write that waits for approval does, in the person's words; the ids are the risk ids of the github tool. */
const titles = {
  "github-labels": () => t("Change labels on GitHub?"),
  "github-describe": () => t("Rewrite a pull request description on GitHub?"),
  "github-push": () => t("Push to a pull request branch on GitHub?"),
  "github-open_pr": () => t("Open a pull request on GitHub?"),
  "github-merge": () => t("Merge on GitHub?"),
  "github-approve": () => t("Approve a pull request on GitHub?"),
  "github-review": () => t("Post a review on GitHub?"),
  "github-ready": () => t("Mark a pull request ready for review on GitHub?"),
  "github-update_branch": () => t("Update a pull request branch on GitHub?"),
  "github-request_reviewers": () => t("Ask for a review on GitHub?"),
  "github-rerun": () => t("Run failed jobs again on GitHub?"),
  "github-close": () => t("Close this on GitHub?"),
  "github-reopen": () => t("Reopen this on GitHub?"),
  "github-issue_create": () => t("Open an issue on GitHub?"),
  "github-issue_edit": () => t("Edit an issue on GitHub?"),
  "github-release_draft": () => t("Draft a release on GitHub?"),
  "github-release_publish": () => t("Publish a release on GitHub?"),
  "github-dismiss_alert": () => t("Dismiss a security alert on GitHub?"),
} as const;

export function githubApprovalTitle(
  approval: Pick<AgentPendingApproval, "tool"> & { risks?: readonly { id: string }[] | undefined },
) {
  if (approval.tool !== "github") return undefined;
  const id = approval.risks?.map((risk) => risk.id).find((id) => id in titles);
  return id ? titles[id as keyof typeof titles]() : t("Change something on GitHub?");
}
