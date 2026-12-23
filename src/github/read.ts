import type { z } from "zod";
import {
  type MergeMethod,
  type Pull,
  type PullCheck,
  type PullComment,
  type PullDetail,
  PullDetailSchema,
  PullSchema,
} from "../../shared/git";
import { run } from "../git/exec";
import { GitHubFailure, type GitHubRepo, graphql, repoVariables } from "./api";
import { BRANCH_PULLS, LIST_PULLS, PULL_CHECKS, PULL_DETAIL } from "./queries";
import {
  branchResponse,
  type check,
  checkResponse,
  type comment,
  detailResponse,
  listResponse,
  more,
  present,
  type pullFields,
  reviewStates,
  type summary,
} from "./responses";

function merge(pull: z.infer<typeof pullFields>): Pull["merge"] {
  if (pull.mergeable === "CONFLICTING") return "conflicting";
  switch (pull.mergeStateStatus) {
    case "BEHIND":
      return "behind";
    case "BLOCKED":
      return "blocked";
    case "CLEAN":
    case "HAS_HOOKS":
    case "UNSTABLE":
      return "clean";
    default:
      return "unknown";
  }
}

function mapPull(pull: z.infer<typeof pullFields>, checks: Pull["checks"], unresolved: number) {
  const review = {
    APPROVED: "approved",
    CHANGES_REQUESTED: "changes_requested",
    REVIEW_REQUIRED: "required",
  } as const;
  return PullSchema.parse({
    repo: pull.repository.nameWithOwner,
    number: pull.number,
    title: pull.title,
    url: pull.url,
    author: pull.author?.login ?? "",
    state: pull.state.toLowerCase(),
    draft: pull.isDraft,
    head: pull.headRefName,
    headSha: pull.headRefOid,
    base: pull.baseRefName,
    checks,
    review: pull.reviewDecision ? review[pull.reviewDecision] : "none",
    merge: merge(pull),
    unresolved,
    insertions: pull.additions,
    deletions: pull.deletions,
    updatedAt: pull.updatedAt,
  });
}

const failedStates = new Set([
  "FAILURE",
  "ERROR",
  "TIMED_OUT",
  "CANCELLED",
  "STARTUP_FAILURE",
  "STALE",
]);
const passedStates = new Set(["SUCCESS", "SKIPPED", "NEUTRAL"]);

function checkState(entry: z.infer<typeof check>): PullCheck["state"] {
  if (entry.__typename === "StatusContext") {
    if (entry.state === "SUCCESS") return "passed";
    return failedStates.has(entry.state) ? "failed" : "pending";
  }
  switch (entry.conclusion) {
    case "SUCCESS":
      return "passed";
    case "NEUTRAL":
    case "SKIPPED":
      return "skipped";
    case "ACTION_REQUIRED":
      return "action_required";
    case "FAILURE":
    case "TIMED_OUT":
    case "CANCELLED":
    case "STARTUP_FAILURE":
    case "STALE":
      return "failed";
    default:
      return "pending";
  }
}

function mapCheck(entry: z.infer<typeof check>): PullCheck {
  const run = entry.__typename === "CheckRun";
  const url = run ? (entry.detailsUrl ?? entry.url) : entry.targetUrl;
  const description = run ? entry.summary : entry.description;
  const startedAt = run ? entry.startedAt : entry.createdAt;
  return {
    id: entry.id,
    name: run ? entry.name : entry.context,
    state: checkState(entry),
    required: entry.isRequired,
    ...(url ? { url } : {}),
    ...(description ? { description } : {}),
    ...(startedAt ? { startedAt } : {}),
    ...(run && entry.completedAt ? { finishedAt: entry.completedAt } : {}),
  };
}

function checkSummary(checks: PullCheck[]): Pull["checks"] {
  if (checks.some((entry) => entry.state === "failed")) return "failing";
  if (checks.some((entry) => entry.state === "pending" || entry.state === "action_required"))
    return "pending";
  return checks.length ? "passing" : "none";
}

function mapSummary(pull: z.infer<typeof summary>) {
  const contexts = pull.commits.nodes[0]?.commit.statusCheckRollup?.contexts;
  const states = [
    ...(contexts?.checkRunCountsByState ?? []),
    ...(contexts?.statusContextCountsByState ?? []),
  ]
    .filter((entry) => entry.count > 0)
    .map((entry) => entry.state);
  const checks = states.some((state) => failedStates.has(state))
    ? "failing"
    : states.some((state) => !passedStates.has(state))
      ? "pending"
      : states.length
        ? "passing"
        : "none";
  return mapPull(
    pull,
    checks,
    present(pull.reviewThreads.nodes).filter((entry) => !entry.isResolved).length,
  );
}

function mapComment(entry: z.infer<typeof comment>): PullComment {
  return {
    id: entry.id,
    author: entry.author?.login ?? "",
    bot: entry.author?.__typename === "Bot",
    body: entry.body,
    url: entry.url,
    createdAt: entry.createdAt,
  };
}

export async function readPullSnapshot(repo: GitHubRepo, number: number, signal?: AbortSignal) {
  const deadline = AbortSignal.timeout(30_000);
  signal = signal ? AbortSignal.any([deadline, signal]) : deadline;
  const { repository, viewer } = await graphql(
    repo.cwd,
    repo.host,
    PULL_DETAIL,
    { ...repoVariables(repo), number },
    detailResponse,
    signal,
  );
  const pull = repository?.pullRequest;
  if (!pull || !repository) throw new GitHubFailure("not_found", "Pull request not found.");
  let contexts = pull.commits.nodes[0]?.commit.statusCheckRollup?.contexts;
  const rawChecks = present(contexts?.nodes ?? []);
  while (contexts?.pageInfo.hasNextPage && contexts.pageInfo.endCursor) {
    const page = await graphql(
      repo.cwd,
      repo.host,
      PULL_CHECKS,
      {
        ...repoVariables(repo),
        number,
        head: pull.headRefOid,
        cursor: contexts.pageInfo.endCursor,
      },
      checkResponse,
      signal,
    );
    contexts = page.repository?.object?.statusCheckRollup?.contexts;
    rawChecks.push(...present(contexts?.nodes ?? []));
  }
  const checks = rawChecks.map(mapCheck);
  const rawThreads = present(pull.reviewThreads.nodes);
  const threads = rawThreads.map((thread) => ({
    id: thread.id,
    path: thread.path,
    line: thread.line,
    resolved: thread.isResolved,
    outdated: thread.isOutdated,
    hunk: thread.firstComment.nodes[0]?.diffHunk ?? "",
    comments: present(thread.comments.nodes).map(mapComment),
  }));
  const rawReviews = present(pull.reviews?.nodes ?? []).filter(
    (entry) => entry.state !== "PENDING",
  );
  const rawComments = present(pull.comments.nodes);
  const methods: MergeMethod[] = [];
  if (repository.mergeCommitAllowed) methods.push("merge");
  if (repository.squashMergeAllowed) methods.push("squash");
  if (repository.rebaseMergeAllowed) methods.push("rebase");
  const preferred = methods.findIndex(
    (method) => method.toUpperCase() === repository.viewerDefaultMergeMethod,
  );
  if (preferred > 0) methods.unshift(...methods.splice(preferred, 1));
  const associations = new Map(
    [
      ...rawComments,
      ...rawReviews,
      ...rawThreads.flatMap((thread) => present(thread.comments.nodes)),
    ]
      .filter(
        (entry) =>
          entry.author?.__typename === "Bot" ||
          ["OWNER", "MEMBER", "COLLABORATOR"].includes(entry.authorAssociation),
      )
      .map((entry) => [entry.id, entry.updatedAt]),
  );
  const result = PullDetailSchema.parse({
    pull: mapPull(pull, checkSummary(checks), threads.filter((thread) => !thread.resolved).length),
    body: pull.body,
    labels: present(pull.labels?.nodes ?? []).map((label) => label.name),
    reviewers: present(pull.reviewRequests?.nodes ?? []).flatMap(
      ({ requestedReviewer: reviewer }) =>
        reviewer?.login
          ? [reviewer.login]
          : reviewer?.organization && reviewer.slug
            ? [`${reviewer.organization.login}/${reviewer.slug}`]
            : [],
    ),
    checks,
    threads,
    methods,
    comments: rawComments.map(mapComment),
    reviews: rawReviews.map((entry) => ({
      ...mapComment(entry),
      verdict: reviewStates[entry.state],
    })),
    canWrite: ["ADMIN", "MAINTAIN", "WRITE"].includes(repository.viewerPermission ?? ""),
    autoMerge: pull.autoMergeRequest !== null,
    truncated:
      [pull.reviewThreads, pull.reviews, pull.comments, pull.labels, pull.reviewRequests].some(
        more,
      ) || rawThreads.some((thread) => more(thread.comments)),
  });
  const workflows = new Map(
    rawChecks.flatMap((entry) => {
      const url = entry.__typename === "CheckRun" ? entry.checkSuite?.workflowRun?.url : undefined;
      if (!url) return [];
      const [owner, name, actions, runs, id] = new URL(url).pathname.split("/").filter(Boolean);
      return owner &&
        name &&
        actions === "actions" &&
        runs === "runs" &&
        id &&
        Number.isSafeInteger(Number(id))
        ? [[entry.id, { repo: `${owner}/${name}`, id }] as const]
        : [];
    }),
  );
  return { detail: result, id: pull.id, viewer: viewer.login, associations, workflows };
}

export async function readPull(
  repo: GitHubRepo,
  number: number,
  signal?: AbortSignal,
): Promise<PullDetail> {
  return (await readPullSnapshot(repo, number, signal)).detail;
}

export async function pullOfBranch(
  repo: GitHubRepo,
  branch: string,
  headOwner: string,
  signal?: AbortSignal,
  openOnly = false,
): Promise<Pull | null> {
  const deadline = AbortSignal.timeout(30_000);
  signal = signal ? AbortSignal.any([deadline, signal]) : deadline;
  const name = repo.repo.split("/")[1];
  const headRepo = (repo.headRepo ?? `${headOwner}/${name}`).toLowerCase();
  for (const states of openOnly ? [["OPEN"]] : [["OPEN"], ["CLOSED", "MERGED"]]) {
    let cursor: string | null = null;
    do {
      const response: z.infer<typeof branchResponse> = await graphql(
        repo.cwd,
        repo.host,
        BRANCH_PULLS,
        { ...repoVariables(repo), branch, states, cursor },
        branchResponse,
        signal,
      );
      const page = response.repository?.pullRequests;
      if (!page) throw new GitHubFailure("not_found", "GitHub repository not found.");
      for (const entry of present(page.nodes)) {
        if (entry.headRepository?.nameWithOwner.toLowerCase() !== headRepo) continue;
        if (entry.state === "OPEN") return mapSummary(entry);
        const ancestor = await run(
          "git",
          repo.cwd,
          ["merge-base", "--is-ancestor", "--", entry.headRefOid, "HEAD"],
          { signal },
        );
        if (ancestor.ok) return mapSummary(entry);
      }
      cursor = page.pageInfo.hasNextPage ? page.pageInfo.endCursor : null;
    } while (cursor);
  }
  return null;
}

export interface PullListOptions {
  state: Pull["state"] | "all";
  involvement?: "all" | "authored" | "reviewing" | undefined;
  query?: string | undefined;
  limit: number;
}

export async function listPulls(repo: GitHubRepo, options: PullListOptions, signal?: AbortSignal) {
  const involvement =
    options.involvement === "authored"
      ? "author:@me"
      : options.involvement === "reviewing"
        ? "review-requested:@me"
        : "";
  const query = [
    `repo:${repo.repo}`,
    "is:pr",
    options.state === "closed"
      ? "is:closed is:unmerged"
      : options.state === "all"
        ? ""
        : `is:${options.state}`,
    involvement,
    options.query,
    "sort:updated-desc",
  ]
    .filter(Boolean)
    .join(" ");
  const result = await graphql(
    repo.cwd,
    repo.host,
    LIST_PULLS,
    {
      query,
      limit: Math.min(100, options.limit),
    },
    listResponse,
    signal,
  );
  return present(result.search.nodes).flatMap((entry) =>
    "number" in entry && entry.repository.nameWithOwner.toLowerCase() === repo.repo.toLowerCase()
      ? [mapSummary(entry)]
      : [],
  );
}
