import { z } from "zod";
import type { Files } from "../files";

const Binding = z.object({ repo: z.string(), number: z.number().int(), lineId: z.string() });
/** A conflicted pull request whose merge the runtime prepared in a sandbox. */
const Merge = z.object({
  repo: z.string(),
  number: z.number().int(),
  /** Branch of the pull request, which receives the merge commit. */
  branch: z.string(),
  /** Branch the pull request targets, merged into the head. */
  base: z.string(),
  /** The files that held conflict markers when the sandbox was cut. */
  files: z.array(z.string()),
  /** Files whose conflict has no markers, each with the reason in plain words; pushing asks the person. */
  unsettled: z.array(z.string()).default([]),
});
const Comment = z.object({
  lineId: z.string(),
  /** The line's latest `reply` text. */
  text: z.string().default(""),
  /** The progress block of the task running for this thread, or the last one when it settled. */
  block: z.string().default(""),
  settled: z.boolean().default(false),
  /** The line posted its result after the task settled: the block moves into a collapsed section. */
  wrapped: z.boolean().default(false),
  commentId: z.number().int().optional(),
  pull: z.boolean().default(false),
  /** When the record last changed; old ones are dropped. */
  updatedAt: z.number().optional(),
});

/** What the GitHub channel remembers between runs. Secrets are not here; they live in the profile secrets. */
export const StoreSchema = z.object({
  app: z
    .object({
      id: z.number().int(),
      slug: z.string(),
      botLogin: z.string(),
      /** What the App asks for on GitHub; unknown until the first refresh. */
      permissions: z.record(z.string(), z.string()).optional(),
    })
    .optional(),
  personLogin: z.string().optional(),
  installations: z
    .array(
      z.object({
        id: z.number().int(),
        account: z.string(),
        type: z.string().default(""),
        /** What this installation accepted, and its page on GitHub. */
        permissions: z.record(z.string(), z.string()).optional(),
        url: z.string().optional(),
        repositories: z.array(z.object({ fullName: z.string(), defaultBranch: z.string() })),
      }),
    )
    .default([]),
  refreshedAt: z.number().default(0),
  etags: z.record(z.string(), z.string()).default({}),
  /** Per repository and feed: the newest `created_at` already handled. */
  cursors: z.record(z.string(), z.string()).default({}),
  /** Issues carrying the `flecten` label at the last poll, per repository. */
  labelled: z.record(z.string(), z.array(z.number())).default({}),
  /** Webhook deliveries already handled, by id and time. */
  seen: z.record(z.string(), z.number()).default({}),
  /** `repo#number`: the head and base commits last examined for a merge conflict. */
  heads: z.record(z.string(), z.string()).default({}),
  described: z.array(z.string()).default([]),
  labelReady: z.array(z.string()).default([]),
  comments: z.record(z.string(), Comment).default({}),
  /** `project/sessionId` of a task delegated for a GitHub thread. */
  binds: z.record(z.string(), Binding).default({}),
  /** Sandbox id of a prepared merge, until its resolution is pushed. */
  merges: z.record(z.string(), Merge).default({}),
  /** Per repository and pull request of a dependency bot: its checks, and whether the line heard. */
  updates: z
    .record(
      z.string(),
      z.record(
        z.string(),
        z.object({
          sha: z.string(),
          status: z.enum(["pending", "failed", "passed"]),
          told: z.boolean(),
        }),
      ),
    )
    .default({}),
  /** Critical and high Dependabot alerts already seen, per repository. */
  alerts: z.record(z.string(), z.array(z.number())).default({}),
});
export type Data = z.infer<typeof StoreSchema>;

export class Store {
  data: Data;
  constructor(private files: Files) {
    this.data = files.read("github.json", StoreSchema, StoreSchema.parse({}));
  }
  save() {
    return this.files.save("github.json", this.data);
  }
}
export const threadKey = (repo: string, number: number) => `${repo}#${number}`;
export const blank = (lineId: string) => ({
  lineId,
  text: "",
  block: "",
  settled: false,
  wrapped: false,
  pull: false,
});
