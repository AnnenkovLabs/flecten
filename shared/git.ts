import { z } from "zod";

/** Whether pull requests work here, and if not, what is missing. */
export const GitHubAccessSchema = z.enum([
  "ready",
  "no_remote",
  "other_host",
  "no_gh",
  "signed_out",
]);
export type GitHubAccess = z.infer<typeof GitHubAccessSchema>;

export const PullSchema = z.object({
  /** `owner/name` of the repository the pull request is opened in. */
  repo: z.string(),
  number: z.number().int().positive(),
  title: z.string(),
  url: z.url(),
  author: z.string(),
  state: z.enum(["open", "merged", "closed"]),
  draft: z.boolean(),
  head: z.string(),
  headSha: z.string(),
  base: z.string(),
  checks: z.enum(["none", "pending", "passing", "failing"]),
  review: z.enum(["none", "required", "approved", "changes_requested"]),
  merge: z.enum(["clean", "conflicting", "behind", "blocked", "unknown"]),
  unresolved: z.number().int().nonnegative(),
  insertions: z.number().int().nonnegative(),
  deletions: z.number().int().nonnegative(),
  updatedAt: z.string(),
});
export type Pull = z.infer<typeof PullSchema>;

export const GitFileSchema = z.object({
  /** Relative to the top folder of the repository. */
  path: z.string(),
  original: z.string().optional(),
  state: z.enum(["added", "modified", "deleted", "renamed", "conflicted"]),
  insertions: z.number().int().nonnegative(),
  deletions: z.number().int().nonnegative(),
  /** Staged in part and changed again. */
  partial: z.boolean().optional(),
});
export type GitFile = z.infer<typeof GitFileSchema>;

export const GitStatusSchema = z.object({
  repository: z.boolean(),
  /** Folder the chat works in: the project, or the worktree of the chat. */
  cwd: z.string(),
  /** Null on a detached HEAD and outside a repository. */
  branch: z.string().nullable(),
  defaultBranch: z.string().nullable(),
  remote: z.object({ name: z.string(), host: z.string(), repo: z.string() }).nullable(),
  /** The repository has at least one remote, on any host. */
  hasRemote: z.boolean(),
  hasUpstream: z.boolean(),
  /** Against the upstream; without one, commits that are on no remote branch. */
  ahead: z.number().int().nonnegative(),
  behind: z.number().int().nonnegative(),
  aheadOfDefault: z.number().int().nonnegative(),
  files: z.array(GitFileSchema),
  /** The list of files is longer than what is sent. */
  truncated: z.boolean(),
  insertions: z.number().int().nonnegative(),
  deletions: z.number().int().nonnegative(),
  /** A merge, rebase, cherry-pick or revert that waits to be finished. */
  operation: z.enum(["merge", "rebase", "cherry-pick", "revert"]).nullable(),
  /** The worktree of this chat, when it has its own. */
  sandbox: z.object({ id: z.string(), path: z.string() }).nullable(),
  access: GitHubAccessSchema,
  /** The pull request of the current branch: the open one, else the latest. */
  pull: PullSchema.nullable(),
});
export type GitStatus = z.infer<typeof GitStatusSchema>;

export const GitActionSchema = z.enum([
  "commit",
  "commit_push",
  "commit_push_pull",
  "push",
  "open_pull",
  "update",
  "init",
]);
export type GitAction = z.infer<typeof GitActionSchema>;

export const GitStepSchema = z.enum(["branch", "message", "commit", "push", "describe", "pull"]);
export type GitStep = z.infer<typeof GitStepSchema>;

export const GitRunSchema = z.object({
  type: z.literal("git.run"),
  /** Picked by the client: names the progress events and the cancel command. */
  actionId: z.string().min(1).max(64),
  sessionId: z.string().min(1).optional(),
  action: GitActionSchema,
  /** The branch the person saw. The action stops before any change when the checkout moved. */
  expectedBranch: z.string().nullable(),
  /** Empty or absent: written from the changes. */
  message: z.string().max(10_000).optional(),
  /** Absent: every changed file. */
  paths: z.array(z.string().min(1)).min(1).max(5_000).optional(),
  /** Moves the work to a new branch first; its name comes from the message. */
  newBranch: z.boolean().optional(),
  draft: z.boolean().optional(),
});
export type GitRun = z.infer<typeof GitRunSchema>;

export const GitResultSchema = z.object({
  branch: z.string().nullable(),
  createdBranch: z.string().optional(),
  commit: z.object({ sha: z.string(), subject: z.string() }).optional(),
  pushed: z.boolean(),
  pull: PullSchema.optional(),
  /** False when an open pull request of the branch was already there. */
  opened: z.boolean(),
  /** Texts the model did not answer for, filled in from the files or the commits instead. */
  unwritten: z.array(z.enum(["commit", "pull"])).optional(),
  status: GitStatusSchema,
});
export type GitResult = z.infer<typeof GitResultSchema>;

export const GitBranchSchema = z.object({
  name: z.string(),
  current: z.boolean(),
  default: z.boolean(),
  /** Only on the remote so far; switching creates the local branch. */
  remote: z.boolean(),
  /** Folder of another worktree that has this branch checked out. */
  worktree: z.string().optional(),
  updatedAt: z.string(),
});
export type GitBranch = z.infer<typeof GitBranchSchema>;

export const PullCheckSchema = z.object({
  id: z.string(),
  name: z.string(),
  state: z.enum(["pending", "passed", "failed", "skipped", "action_required"]),
  required: z.boolean(),
  url: z.string().optional(),
  description: z.string().optional(),
  startedAt: z.string().optional(),
  finishedAt: z.string().optional(),
});
export type PullCheck = z.infer<typeof PullCheckSchema>;

export const PullCommentSchema = z.object({
  id: z.string(),
  author: z.string(),
  bot: z.boolean(),
  body: z.string(),
  url: z.string(),
  createdAt: z.string(),
});
export type PullComment = z.infer<typeof PullCommentSchema>;

export const PullThreadSchema = z.object({
  id: z.string(),
  path: z.string(),
  line: z.number().int().positive().nullable(),
  resolved: z.boolean(),
  outdated: z.boolean(),
  /** The lines of the diff the thread was written against. */
  hunk: z.string(),
  comments: z.array(PullCommentSchema),
});
export type PullThread = z.infer<typeof PullThreadSchema>;

export const PullReviewSchema = PullCommentSchema.extend({
  verdict: z.enum(["approved", "changes_requested", "commented", "dismissed"]),
});

export const MergeMethodSchema = z.enum(["squash", "merge", "rebase"]);
export type MergeMethod = z.infer<typeof MergeMethodSchema>;

export const PullDetailSchema = z.object({
  pull: PullSchema,
  body: z.string(),
  labels: z.array(z.string()),
  reviewers: z.array(z.string()),
  checks: z.array(PullCheckSchema),
  threads: z.array(PullThreadSchema),
  reviews: z.array(PullReviewSchema),
  comments: z.array(PullCommentSchema),
  /** Allowed by the repository, the one to offer first in front. */
  methods: z.array(MergeMethodSchema),
  canWrite: z.boolean(),
  autoMerge: z.boolean(),
  /** GitHub holds more than what was read. */
  truncated: z.boolean(),
});
export type PullDetail = z.infer<typeof PullDetailSchema>;

const Target = {
  sessionId: z.string().min(1).optional(),
  number: z.number().int().positive(),
};
/** One change of a pull request made by the person in the panel. */
export const PullActSchema = z.discriminatedUnion("operation", [
  z.object({
    ...Target,
    operation: z.literal("merge"),
    method: MergeMethodSchema,
    /** The head the person saw; the merge is refused when it moved. */
    headSha: z.string().min(1),
    /** Merge by itself once the requirements are met. */
    auto: z.boolean().optional(),
  }),
  z.object({
    ...Target,
    operation: z.enum(["ready", "draft", "close", "reopen", "cancel_auto_merge", "update_branch"]),
  }),
  z.object({ ...Target, operation: z.literal("rerun"), check: z.string().optional() }),
  z.object({
    ...Target,
    operation: z.literal("comment"),
    body: z.string().trim().min(1).max(60_000),
  }),
  z.object({
    ...Target,
    operation: z.literal("reply"),
    threadId: z.string().min(1),
    body: z.string().trim().min(1).max(60_000),
  }),
  z.object({
    ...Target,
    operation: z.literal("resolve"),
    threadId: z.string().min(1),
    resolved: z.boolean(),
  }),
]);
export type PullAct = z.infer<typeof PullActSchema>;

export const PullLinkSchema = z.object({
  pull: PullSchema,
  watching: z.boolean(),
  /** What the last wake told the agent. */
  news: z.object({ at: z.string(), items: z.array(z.string()) }).optional(),
});
export type PullLink = z.infer<typeof PullLinkSchema>;
/** Pull requests of the chats of a project, by session id. */
export const PullLinksSchema = z.record(z.string(), z.array(PullLinkSchema));
export type PullLinks = z.infer<typeof PullLinksSchema>;

export const GitEventSchema = z.discriminatedUnion("type", [
  /** The repository of the project or of a chat's worktree changed; clients ask for its status. */
  z.object({ type: z.literal("git.changed"), cwd: z.string() }),
  z.object({
    type: z.literal("git.progress"),
    actionId: z.string(),
    step: GitStepSchema,
    /** Latest line a hook or git printed. */
    line: z.string().optional(),
  }),
  z.object({ type: z.literal("pulls.changed"), links: PullLinksSchema }),
]);
export type GitEvent = z.infer<typeof GitEventSchema>;
