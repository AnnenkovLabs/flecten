import { z } from "zod";

export const string = z.string();
export const maybe = string.nullish();
export const count = z.number().int().nonnegative();
export const nodes = <T>(item: z.ZodType<T>) => z.object({ nodes: z.array(item.nullable()) });
export const connection = <T>(item: z.ZodType<T>) => nodes(item).extend({ totalCount: count });
export const present = <T>(items: (T | null)[]) => items.filter((item): item is T => item !== null);
export const more = (list: { totalCount: number; nodes: unknown[] } | null | undefined) =>
  Boolean(list && list.totalCount > list.nodes.length);

export const check = z.discriminatedUnion("__typename", [
  z.object({
    __typename: z.literal("CheckRun"),
    id: string,
    name: string,
    status: string,
    conclusion: maybe,
    summary: maybe,
    detailsUrl: maybe,
    url: maybe,
    startedAt: maybe,
    completedAt: maybe,
    isRequired: z.boolean(),
    checkSuite: z.object({ workflowRun: z.object({ url: z.url() }).nullish() }).nullish(),
  }),
  z.object({
    __typename: z.literal("StatusContext"),
    id: string,
    context: string,
    state: string,
    description: maybe,
    targetUrl: maybe,
    createdAt: maybe,
    isRequired: z.boolean(),
  }),
]);
export const pageInfo = z.object({ hasNextPage: z.boolean(), endCursor: string.nullable() });
export const checkPage = connection(check).extend({ pageInfo });
export const checkRollup = z.object({ contexts: checkPage }).nullable();
export const checkResponse = z.object({
  repository: z
    .object({
      object: z.object({ statusCheckRollup: checkRollup }).nullish(),
    })
    .nullable(),
});
export const stateCounts = z.array(z.object({ count, state: string }));
export const comment = z.object({
  id: string,
  author: z.object({ login: string, __typename: string }).nullable(),
  authorAssociation: string,
  body: string,
  url: string,
  createdAt: string,
  updatedAt: string,
});
export const reviewStates = {
  APPROVED: "approved",
  CHANGES_REQUESTED: "changes_requested",
  COMMENTED: "commented",
  DISMISSED: "dismissed",
  PENDING: null,
} as const;
export const pullFields = z.object({
  id: string,
  number: z.number().int().positive(),
  title: string,
  url: z.url(),
  author: z.object({ login: string }).nullable(),
  state: z.enum(["OPEN", "CLOSED", "MERGED"]),
  isDraft: z.boolean(),
  headRefName: string,
  headRefOid: string,
  baseRefName: string,
  reviewDecision: z.enum(["APPROVED", "CHANGES_REQUESTED", "REVIEW_REQUIRED"]).nullable(),
  mergeable: string,
  mergeStateStatus: string,
  additions: count,
  deletions: count,
  updatedAt: string,
  repository: z.object({ nameWithOwner: string }),
  headRepository: z.object({ nameWithOwner: string }).nullable(),
});
export const summary = pullFields.extend({
  commits: nodes(
    z.object({
      commit: z.object({
        statusCheckRollup: z
          .object({
            contexts: z.object({
              checkRunCountsByState: stateCounts,
              statusContextCountsByState: stateCounts,
            }),
          })
          .nullable(),
      }),
    }),
  ),
  reviewThreads: connection(z.object({ isResolved: z.boolean() })),
});
export const detail = pullFields.extend({
  body: string,
  autoMergeRequest: z.object({ enabledAt: string }).nullable(),
  labels: connection(z.object({ name: string })).nullable(),
  reviewRequests: connection(
    z.object({
      requestedReviewer: z
        .object({
          login: string.optional(),
          slug: string.optional(),
          organization: z.object({ login: string }).optional(),
        })
        .nullable(),
    }),
  ).nullable(),
  commits: nodes(
    z.object({
      commit: z.object({
        statusCheckRollup: checkRollup,
      }),
    }),
  ),
  reviewThreads: connection(
    z.object({
      id: string,
      path: string,
      line: z.number().int().positive().nullable(),
      isResolved: z.boolean(),
      isOutdated: z.boolean(),
      firstComment: nodes(z.object({ diffHunk: string })),
      comments: connection(comment),
    }),
  ),
  reviews: connection(
    comment.extend({ state: z.enum(Object.keys(reviewStates) as (keyof typeof reviewStates)[]) }),
  ).nullable(),
  comments: connection(comment),
});
export const detailResponse = z.object({
  viewer: z.object({ login: string }),
  repository: z
    .object({
      pullRequest: detail.nullable(),
      mergeCommitAllowed: z.boolean(),
      squashMergeAllowed: z.boolean(),
      rebaseMergeAllowed: z.boolean(),
      viewerDefaultMergeMethod: string,
      viewerPermission: maybe,
    })
    .nullable(),
});
export const branchResponse = z.object({
  repository: z
    .object({
      pullRequests: nodes(summary).extend({
        pageInfo,
      }),
    })
    .nullable(),
});
export const listResponse = z.object({
  search: nodes(
    z.union([
      summary.extend({ __typename: z.literal("PullRequest") }),
      z.object({ __typename: string.refine((kind) => kind !== "PullRequest") }),
    ]),
  ),
});
