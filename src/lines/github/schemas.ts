import { z } from "zod";

// Every GitHub response is parsed with one of these at the boundary; unknown fields are dropped.
const User = z.object({ login: z.string(), type: z.string().optional() });
const Label = z.object({ name: z.string() });
const text = z
  .string()
  .nullish()
  .transform((value) => value ?? "");

const Permissions = z.record(z.string(), z.string()).optional();
export const Installation = z.object({
  id: z.number().int(),
  account: User.nullable(),
  permissions: Permissions,
  html_url: z.string().optional(),
});
export const AppInfo = z.object({ permissions: Permissions });
export const Repository = z.object({
  full_name: z.string(),
  default_branch: z.string().default("main"),
});
export const Repositories = z.object({ repositories: z.array(Repository) });
export const AccessToken = z.object({ token: z.string(), expires_at: z.string() });
export const Conversion = z.object({
  id: z.number().int(),
  slug: z.string(),
  pem: z.string(),
  webhook_secret: z.string().nullable(),
});
export const Permission = z.object({ permission: z.string() });

export const Comment = z.object({
  id: z.number().int(),
  html_url: z.string(),
  body: text,
  user: User.nullable(),
  created_at: z.string(),
  updated_at: z.string(),
  issue_url: z.string().optional(),
  pull_request_url: z.string().optional(),
});
export const Issue = z.object({
  number: z.number().int(),
  title: z.string(),
  body: text,
  state: z.string(),
  html_url: z.string(),
  user: User.nullable(),
  labels: z.array(Label),
  created_at: z.string(),
  updated_at: z.string(),
  pull_request: z.object({}).optional(),
});
const Ref = z.object({
  ref: z.string(),
  sha: z.string(),
  repo: z.object({ full_name: z.string() }).nullable(),
});
export const Pull = z.object({
  number: z.number().int(),
  title: z.string(),
  body: text,
  state: z.string(),
  html_url: z.string(),
  user: User.nullable(),
  draft: z.boolean().optional(),
  merged: z.boolean().optional(),
  merged_at: z.string().nullish(),
  mergeable_state: z.string().optional(),
  head: Ref,
  base: Ref,
  labels: z.array(Label).default([]),
  changed_files: z.number().int().optional(),
  created_at: z.string().optional(),
  node_id: z.string().optional(),
});
export const PullFile = z.object({
  filename: z.string(),
  additions: z.number().int().default(0),
  deletions: z.number().int().default(0),
});
export const Commit = z.object({ commit: z.object({ message: z.string() }) });
export const Review = z.object({
  id: z.number().int(),
  state: z.string(),
  body: text,
  user: User.nullable(),
});
export const CheckRun = z.object({
  id: z.number().int(),
  name: z.string(),
  status: z.string(),
  conclusion: z.string().nullable(),
  html_url: z.string().nullish(),
  head_sha: z.string(),
  app: z.object({ slug: z.string() }).nullish(),
  output: z.object({ title: text, summary: text }).optional(),
});
export const CheckRuns = z.object({ check_runs: z.array(CheckRun) });
export const IssueEvent = z.object({
  event: z.string(),
  actor: User.nullable(),
  label: Label.optional(),
  created_at: z.string(),
});
export const Search = z.object({ items: z.array(Issue) });
export const Created = z.object({ id: z.number().int(), html_url: z.string() });

// Webhook payloads: only the fields the handlers read.
const Repo = z.object({ full_name: z.string() });
export const Delivery = z.discriminatedUnion("event", [
  z.object({
    event: z.literal("issue_comment"),
    payload: z.object({ action: z.string(), repository: Repo, issue: Issue, comment: Comment }),
  }),
  z.object({
    event: z.literal("pull_request_review_comment"),
    payload: z.object({
      action: z.string(),
      repository: Repo,
      pull_request: Pull,
      comment: Comment,
    }),
  }),
  z.object({
    event: z.literal("issues"),
    payload: z.object({
      action: z.string(),
      repository: Repo,
      issue: Issue,
      sender: User,
      label: Label.optional(),
    }),
  }),
  z.object({
    event: z.literal("pull_request"),
    payload: z.object({
      action: z.string(),
      repository: Repo,
      pull_request: Pull,
      sender: User,
      label: Label.optional(),
    }),
  }),
  z.object({
    event: z.literal("check_run"),
    payload: z.object({
      action: z.string(),
      repository: Repo,
      check_run: CheckRun.extend({
        pull_requests: z.array(z.object({ number: z.number().int() })),
      }),
    }),
  }),
]);
export type Delivery = z.infer<typeof Delivery>;
export type Comment = z.infer<typeof Comment>;
export type Issue = z.infer<typeof Issue>;
export type Pull = z.infer<typeof Pull>;
export type CheckRun = z.infer<typeof CheckRun>;
