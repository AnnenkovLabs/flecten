import type { Pull, PullCheck, PullDetail, PullThread } from "../../../../shared/git";
import { t } from "../i18n.svelte";

/** Drafts for the composer. The person reads and sends them. */
export const REVIEW_LIMIT = 10;

export function conflictPrompt(pull: Pull): string {
  return t(
    "Pull request #{0} has conflicts with {1}. Bring the branch {2} up to date with {1}, keep the intent of both sides in every conflict, run the checks of the project and push. The result is good when the pull request merges cleanly and the checks pass.",
    [pull.number, pull.base, pull.head],
  );
}

export function checksPrompt(pull: Pull, checks: readonly PullCheck[]): string {
  const list = checks.map((check) => `- ${check.name}${check.url ? `: ${check.url}` : ""}`);
  return [
    t(
      "Checks fail on pull request #{0}. Read the logs of the checks below, find the cause, fix it in the code, run the same check here and push. The result is good when these checks pass for the right reason.",
      [pull.number],
    ),
    ...(list.length ? [list.join("\n")] : []),
  ].join("\n\n");
}

type Said = { author: string; body: string };

function quote(heading: Said, place: string, replies: readonly Said[] = []): string {
  const text = [heading.body, ...replies.map((reply) => `\n${reply.author}: ${reply.body}`)]
    .join("\n")
    .split("\n")
    .map((line) => `> ${line}`)
    .join("\n");
  const title = `## ${t("Review comment by {0}", [heading.author])}`;
  return [title, ...(place ? [place] : []), text].join("\n\n");
}

function quoteThread(thread: PullThread): string {
  const [first = { author: "", body: "" }, ...replies] = thread.comments;
  const where = thread.line === null ? thread.path : `${thread.path}:${thread.line}`;
  return quote(first, `\`${where}\` · ${t("Thread {0}", [thread.id])}`, replies);
}

/** Without open threads, the reviews that ask for changes say what is wanted. */
export function reviewPrompt(
  pull: Pull,
  threads: readonly PullThread[],
  reviews: PullDetail["reviews"] = [],
): string {
  const asked = threads.length
    ? threads.map(quoteThread)
    : reviews
        .filter((review) => review.verdict === "changes_requested" && review.body)
        .map((review) => quote(review, ""));
  return [
    t(
      "Address the review of pull request #{0}. Weigh each comment below, change the code where the comment is right, answer it on GitHub and settle its thread. The result is good when every comment has an answer and the change is pushed.",
      [pull.number],
    ),
    ...asked.slice(0, REVIEW_LIMIT),
  ].join("\n\n");
}
