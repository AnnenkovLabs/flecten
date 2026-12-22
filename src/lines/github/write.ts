import { z } from "zod";
import { ALERT_PATHS, type AlertKind } from "./alerts";
import { merge } from "./merge-pulls";
import { Release } from "./reports";
import { Created, Issue } from "./schemas";
import { need, pullOf, send, type Writing } from "./writing";

export const WRITES = [
  "review",
  "rerun",
  "ready",
  "update_branch",
  "request_reviewers",
  "close",
  "reopen",
  "issue_create",
  "issue_edit",
  "release_draft",
  "release_publish",
  "dismiss_alert",
  "merge",
] as const;
export type Write = (typeof WRITES)[number];

export interface WriteArgs {
  number?: number | undefined;
  numbers?: number[] | undefined;
  method?: "merge" | "squash" | "rebase" | undefined;
  verdict?: "approve" | "request_changes" | "comment" | undefined;
  comments?:
    | { path: string; line: number; start_line?: number | undefined; body: string }[]
    | undefined;
  run?: number | undefined;
  reviewers?: string[] | undefined;
  teams?: string[] | undefined;
  reason?: string | undefined;
  title?: string | undefined;
  body?: string | undefined;
  labels?: string[] | undefined;
  assignees?: string[] | undefined;
  tag?: string | undefined;
  ref?: string | undefined;
  kind?: AlertKind | undefined;
}

/** Why an alert may be closed, as GitHub words it for each kind. */
const REASONS = {
  dependabot: ["fix_started", "inaccurate", "no_bandwidth", "not_used", "tolerable_risk"],
  code_scanning: ["false positive", "won't fix", "used in tests"],
  secret_scanning: ["false_positive", "wont_fix", "revoked", "used_in_tests"],
} as const;
const EVENTS = {
  approve: "APPROVE",
  request_changes: "REQUEST_CHANGES",
  comment: "COMMENT",
} as const;

async function review(w: Writing, a: WriteArgs) {
  const number = need(a.number, "number");
  const verdict = need(a.verdict, "verdict");
  const pull = await pullOf(w, number);
  const author = pull.user?.login ?? "unknown";
  const theirs = author !== w.gh.app.person;
  if (verdict === "approve" && theirs)
    await w.ask(
      "approve",
      `Approve ${w.repo}#${number} "${pull.title}" by ${author} at ${pull.head.sha.slice(0, 7)}. ${a.body ?? ""}`,
    );
  else if (!w.personal(number))
    await w.ask("review", `Post a review on ${w.repo}#${number}: ${a.body ?? verdict}`);
  await send(w, "POST", `/pulls/${number}/reviews`, {
    event: EVENTS[verdict],
    // The review is of the commit that was read; a later push does not inherit it.
    commit_id: pull.head.sha,
    ...(a.body ? { body: a.body } : {}),
    comments: (a.comments ?? []).map((c) => ({
      path: c.path,
      line: c.line,
      side: "RIGHT",
      ...(c.start_line ? { start_line: c.start_line, start_side: "RIGHT" } : {}),
      body: c.body,
    })),
  });
  return "Posted the review.";
}

async function findRelease(w: Writing, tag: string) {
  const { data } = await w.gh.get(
    w.repo,
    `/repos/${w.repo}/releases?per_page=100`,
    Release.array(),
  );
  return data?.find((r) => r.tag_name === tag);
}

async function releaseDraft(w: Writing, a: WriteArgs) {
  const tag = need(a.tag, "tag");
  const found = await findRelease(w, tag);
  if (found && !found.draft)
    throw new Error(`${tag} is published already. A published tag never moves; use a new version.`);
  if (!w.personal()) await w.ask("release_draft", `Draft the release ${tag} of ${w.repo}`);
  await send(w, found ? "PATCH" : "POST", found ? `/releases/${found.id}` : "/releases", {
    tag_name: tag,
    target_commitish: a.ref ?? w.gh.defaultBranch(w.repo),
    name: a.title ?? tag,
    draft: true,
    ...(a.body ? { body: a.body } : found ? {} : { generate_release_notes: true }),
  });
  const draft = await findRelease(w, tag);
  return `${found ? "Updated" : "Created"} the draft release ${tag}. ${draft?.html_url ?? ""}`;
}

export async function write(w: Writing, operation: Write, a: WriteArgs): Promise<string> {
  const { repo } = w;
  const number = () => need(a.number, "number");
  const unless = async (what: string, target: string, n?: number) => {
    if (!w.personal(n)) await w.ask(what, target);
  };
  switch (operation) {
    case "review":
      return review(w, a);
    case "rerun": {
      const run = need(a.run, "run");
      await unless("rerun", `Run the failed jobs of run ${run} in ${repo} again`);
      await send(w, "POST", `/actions/runs/${run}/rerun-failed-jobs`);
      return "The failed jobs are running again.";
    }
    case "ready": {
      const n = number();
      const pull = await pullOf(w, n);
      await unless("ready", `Mark ${repo}#${n} "${pull.title}" ready for review`, n);
      await w.gh.graphql(
        repo,
        "mutation($id: ID!) { markPullRequestReadyForReview(input: { pullRequestId: $id }) { clientMutationId } }",
        { id: need(pull.node_id, "a pull request GitHub knows") },
        z.unknown(),
      );
      return "Marked it ready for review.";
    }
    case "update_branch": {
      const n = number();
      const pull = await pullOf(w, n);
      await unless("update_branch", `Merge ${pull.base.ref} into the branch of ${repo}#${n}`, n);
      await send(w, "PUT", `/pulls/${n}/update-branch`, { expected_head_sha: pull.head.sha });
      return "GitHub is merging the base branch into it.";
    }
    case "request_reviewers": {
      const n = number();
      if (!a.reviewers?.length && !a.teams?.length) throw new Error("Give reviewers or teams.");
      const names = [...(a.reviewers ?? []), ...(a.teams ?? [])].join(", ");
      await unless("request_reviewers", `Ask ${names} to review ${repo}#${n}`, n);
      await send(w, "POST", `/pulls/${n}/requested_reviewers`, {
        reviewers: a.reviewers ?? [],
        team_reviewers: a.teams ?? [],
      });
      return `Asked ${names} for a review.`;
    }
    case "close":
    case "reopen": {
      const n = number();
      const reason =
        operation === "reopen"
          ? "reopened"
          : z.enum(["completed", "not_planned", "duplicate"]).parse(a.reason ?? "completed");
      const word = operation === "close" ? "Close" : "Reopen";
      await unless(operation, `${word} ${repo}#${n} (${reason})`, n);
      await send(w, "PATCH", `/issues/${n}`, {
        state: operation === "close" ? "closed" : "open",
        state_reason: reason,
      });
      return operation === "close" ? "Closed." : "Reopened.";
    }
    case "issue_create": {
      const title = need(a.title, "title");
      await unless("issue_create", `Open an issue in ${repo}: ${title}`);
      const token = await w.gh.app.repoToken(repo, w.signal);
      const { data } = await w.gh.app.api.send(
        "POST",
        `/repos/${repo}/issues`,
        token,
        Created.extend({ number: Issue.shape.number }),
        {
          body: { title, body: a.body ?? "", labels: a.labels ?? [], assignees: a.assignees ?? [] },
          signal: w.signal,
        },
      );
      return `Opened ${repo}#${data?.number}. ${data?.html_url}`;
    }
    case "issue_edit": {
      const n = number();
      await unless("issue_edit", `Edit ${repo}#${n}: ${a.title ?? a.body ?? ""}`, n);
      await send(w, "PATCH", `/issues/${n}`, {
        ...(a.title ? { title: a.title } : {}),
        ...(a.body === undefined ? {} : { body: a.body }),
        ...(a.assignees ? { assignees: a.assignees } : {}),
      });
      return "Edited it.";
    }
    case "release_draft":
      return releaseDraft(w, a);
    case "release_publish": {
      const tag = need(a.tag, "tag");
      const found = await findRelease(w, tag);
      if (!found?.draft) throw new Error(`There is no draft release ${tag}.`);
      await w.ask(
        "release_publish",
        `Publish the release ${tag} "${found.name ?? ""}" of ${repo} ${found.html_url}`,
      );
      await send(w, "PATCH", `/releases/${found.id}`, { draft: false });
      return `Published ${tag}.`;
    }
    case "dismiss_alert": {
      const kind = need(a.kind, "kind");
      const n = number();
      const reason = z.enum(REASONS[kind]).parse(need(a.reason, "reason"));
      const comment = a.body?.slice(0, 280);
      await w.ask(
        "dismiss_alert",
        `Dismiss ${kind} alert ${n} of ${repo} as "${reason}". ${comment ?? ""}`,
      );
      await send(
        w,
        "PATCH",
        `/${ALERT_PATHS[kind]}/${n}`,
        kind === "secret_scanning"
          ? {
              state: "resolved",
              resolution: reason,
              ...(comment ? { resolution_comment: comment } : {}),
            }
          : {
              state: "dismissed",
              dismissed_reason: reason,
              ...(comment ? { dismissed_comment: comment } : {}),
            },
      );
      return "Dismissed the alert.";
    }
    case "merge":
      return merge(w, a.numbers ?? [number()], a.method);
  }
}
