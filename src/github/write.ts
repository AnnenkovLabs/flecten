import { z } from "zod";
import type { PullAct } from "../../shared/git";
import { GitHubFailure, type GitHubRepo, graphql, repoVariables, rest } from "./api";
import { mutation, REPOSITORY_ID } from "./queries";
import { pullOfBranch, readPull, readPullSnapshot } from "./read";

const node = z.object({ id: z.string() });
const number = z.object({ number: z.number().int().positive() });
const empty = z.null();
const repoResponse = z.object({ repository: node.nullable() });
const checkRuns = z.object({
  check_runs: z.array(
    z.object({
      id: z.number().int().positive(),
      node_id: z.string(),
    }),
  ),
});
const movedHead = "New commits arrived in this pull request. Look at them, then merge.";

function change(
  repo: GitHubRepo,
  field: string,
  type: string,
  input: Record<string, unknown>,
  signal: AbortSignal,
  resultField = "pullRequest",
) {
  return graphql(
    repo.cwd,
    repo.host,
    mutation(field, type, `${resultField} { id }`),
    { input },
    z.object({ [field]: z.object({ [resultField]: node }) }),
    signal,
  );
}

function deadline(signal?: AbortSignal) {
  const timeout = AbortSignal.timeout(120_000);
  return signal ? AbortSignal.any([signal, timeout]) : timeout;
}

export interface OpenPullOptions {
  cwd: string;
  repo: GitHubRepo;
  head: string;
  base: string;
  title: string;
  body: string;
  draft?: boolean | undefined;
}

export async function openPull(input: OpenPullOptions, signal?: AbortSignal) {
  signal = deadline(signal);
  const repo = { ...input.repo, cwd: input.cwd };
  const headRepo = repo.headRepo ?? repo.repo;
  const headOwner = headRepo.split("/")[0] ?? "";
  const existing = await pullOfBranch(repo, input.head, headOwner, signal, true);
  if (existing) return { pull: existing, opened: false };
  const repositoryId = async (target: GitHubRepo) => {
    const response = await graphql(
      target.cwd,
      target.host,
      REPOSITORY_ID,
      repoVariables(target),
      repoResponse,
      signal,
    );
    if (!response.repository) throw new GitHubFailure("not_found", "GitHub repository not found.");
    return response.repository.id;
  };
  const fork = headRepo.toLowerCase() !== repo.repo.toLowerCase();
  const [baseId, headId] = await Promise.all([
    repositoryId(repo),
    fork ? repositoryId({ ...repo, repo: headRepo }) : undefined,
  ]);
  const created = await graphql(
    repo.cwd,
    repo.host,
    mutation("createPullRequest", "CreatePullRequestInput", "pullRequest { number }"),
    {
      input: {
        repositoryId: baseId,
        baseRefName: input.base,
        headRefName: fork ? `${headOwner}:${input.head}` : input.head,
        ...(headId ? { headRepositoryId: headId } : {}),
        title: input.title,
        body: input.body,
        draft: input.draft ?? false,
      },
    },
    z.object({ createPullRequest: z.object({ pullRequest: number }) }),
    signal,
  );
  return {
    pull: (await readPull(repo, created.createPullRequest.pullRequest.number, signal)).pull,
    opened: true,
  };
}

export async function checkRunIds(
  repo: GitHubRepo,
  sha: string,
  ids: ReadonlySet<string>,
  signal: AbortSignal,
) {
  const result = new Map<string, number>();
  for (let page = 1; result.size < ids.size; page++) {
    const response = await rest(
      repo.cwd,
      repo.host,
      "GET",
      `repos/${repo.repo}/commits/${encodeURIComponent(sha)}/check-runs?per_page=100&page=${page}`,
      undefined,
      checkRuns,
      signal,
    );
    for (const check of response.check_runs) {
      if (ids.has(check.node_id)) result.set(check.node_id, check.id);
    }
    if (response.check_runs.length < 100) break;
  }
  return result;
}

async function rerun(
  repo: GitHubRepo,
  snapshot: Awaited<ReturnType<typeof readPullSnapshot>>,
  check: string | undefined,
  signal: AbortSignal,
) {
  const failed = snapshot.detail.checks.filter(
    (entry) => entry.state === "failed" && (!check || entry.name === check || entry.id === check),
  );
  const workflows = new Set<string>();
  const other = new Set<string>();
  for (const entry of failed) {
    const workflow = snapshot.workflows.get(entry.id);
    if (workflow)
      workflows.add(`repos/${workflow.repo}/actions/runs/${workflow.id}/rerun-failed-jobs`);
    else other.add(entry.id);
  }
  const ids = await checkRunIds(repo, snapshot.detail.pull.headSha, other, signal);
  for (const path of workflows) await rest(repo.cwd, repo.host, "POST", path, {}, empty, signal);
  for (const id of ids.values())
    await rest(
      repo.cwd,
      repo.host,
      "POST",
      `repos/${repo.repo}/check-runs/${id}/rerequest`,
      {},
      empty,
      signal,
    );
}

const simpleActions = {
  ready: ["markPullRequestReadyForReview", "MarkPullRequestReadyForReviewInput"],
  draft: ["convertPullRequestToDraft", "ConvertPullRequestToDraftInput"],
  close: ["closePullRequest", "ClosePullRequestInput"],
  reopen: ["reopenPullRequest", "ReopenPullRequestInput"],
  cancel_auto_merge: ["disablePullRequestAutoMerge", "DisablePullRequestAutoMergeInput"],
  update_branch: ["updatePullRequestBranch", "UpdatePullRequestBranchInput"],
} as const;

export async function act(repo: GitHubRepo, action: PullAct, signal?: AbortSignal) {
  signal = deadline(signal);
  const snapshot = await readPullSnapshot(repo, action.number, signal);
  const pullRequestId = snapshot.id;
  switch (action.operation) {
    case "merge": {
      if (snapshot.detail.pull.headSha !== action.headSha)
        throw new GitHubFailure("invalid", movedHead);
      const field = action.auto ? "enablePullRequestAutoMerge" : "mergePullRequest";
      const type = action.auto ? "EnablePullRequestAutoMergeInput" : "MergePullRequestInput";
      try {
        await change(
          repo,
          field,
          type,
          {
            pullRequestId,
            mergeMethod: action.method.toUpperCase(),
            expectedHeadOid: action.headSha,
          },
          signal,
        );
      } catch (error) {
        if (!(error instanceof GitHubFailure) || error.kind !== "invalid") throw error;
        const latest = await readPull(repo, action.number, signal).catch(() => undefined);
        if (latest && latest.pull.headSha !== action.headSha)
          throw new GitHubFailure("invalid", movedHead);
        throw error;
      }
      break;
    }
    case "comment":
      await graphql(
        repo.cwd,
        repo.host,
        mutation("addComment", "AddCommentInput", "commentEdge { node { id } }"),
        { input: { subjectId: pullRequestId, body: action.body } },
        z.object({ addComment: z.object({ commentEdge: z.object({ node }) }) }),
        signal,
      );
      break;
    case "reply":
      await change(
        repo,
        "addPullRequestReviewThreadReply",
        "AddPullRequestReviewThreadReplyInput",
        {
          pullRequestReviewThreadId: action.threadId,
          body: action.body,
        },
        signal,
        "comment",
      );
      break;
    case "resolve": {
      const field = action.resolved ? "resolveReviewThread" : "unresolveReviewThread";
      const type = action.resolved ? "ResolveReviewThreadInput" : "UnresolveReviewThreadInput";
      await change(repo, field, type, { threadId: action.threadId }, signal, "thread");
      break;
    }
    case "rerun":
      await rerun(repo, snapshot, action.check, signal);
      break;
    default: {
      const [field, type] = simpleActions[action.operation];
      await change(repo, field, type, { pullRequestId }, signal);
    }
  }
  return readPull(repo, action.number, signal);
}

export interface PullUpdate {
  title?: string | undefined;
  body?: string | undefined;
  base?: string | undefined;
  draft?: boolean | undefined;
  state?: "open" | "closed" | undefined;
  labels?: string[] | undefined;
  reviewers?: string[] | undefined;
}

export async function updatePull(
  repo: GitHubRepo,
  pullNumber: number,
  update: PullUpdate,
  signal?: AbortSignal,
) {
  signal = deadline(signal);
  const { title, body, base, state, draft, labels, reviewers } = update;
  const snapshot = await readPullSnapshot(repo, pullNumber, signal);
  const patch = { title, body, base, state: state === "open" ? state : undefined };
  if (Object.values(patch).some((value) => value !== undefined))
    await rest(
      repo.cwd,
      repo.host,
      "PATCH",
      `repos/${repo.repo}/pulls/${pullNumber}`,
      patch,
      number,
      signal,
    );
  if (draft !== undefined && draft !== snapshot.detail.pull.draft) {
    const [field, type] = simpleActions[draft ? "draft" : "ready"];
    await change(repo, field, type, { pullRequestId: snapshot.id }, signal);
  }
  if (labels !== undefined)
    await rest(
      repo.cwd,
      repo.host,
      "PUT",
      `repos/${repo.repo}/issues/${pullNumber}/labels`,
      { labels },
      z.array(z.object({ name: z.string() })),
      signal,
    );
  if (reviewers?.length) {
    const users: string[] = [];
    const teams: string[] = [];
    for (const reviewer of reviewers) {
      const [user, team] = reviewer.split("/");
      if (team) teams.push(team);
      else if (user) users.push(user);
    }
    await rest(
      repo.cwd,
      repo.host,
      "POST",
      `repos/${repo.repo}/pulls/${pullNumber}/requested_reviewers`,
      { reviewers: users, team_reviewers: teams },
      number,
      signal,
    );
  }
  if (state === "closed" && snapshot.detail.pull.state === "open") {
    const [field, type] = simpleActions.close;
    await change(repo, field, type, { pullRequestId: snapshot.id }, signal);
  }
  return readPull(repo, pullNumber, signal);
}

export interface PullReview {
  verdict: "approve" | "request_changes" | "comment";
  body?: string | undefined;
  comments?: { path: string; line: number; body: string }[] | undefined;
}

export async function review(
  repo: GitHubRepo,
  pullNumber: number,
  review: PullReview,
  signal?: AbortSignal,
) {
  signal = deadline(signal);
  const { id, detail } = await readPullSnapshot(repo, pullNumber, signal);
  await change(
    repo,
    "addPullRequestReview",
    "AddPullRequestReviewInput",
    {
      pullRequestId: id,
      commitOID: detail.pull.headSha,
      event: review.verdict.toUpperCase(),
      body: review.body,
      threads: review.comments?.map((comment) => ({ ...comment, side: "RIGHT" })),
    },
    signal,
    "pullRequestReview",
  );
  return readPull(repo, pullNumber, signal);
}
