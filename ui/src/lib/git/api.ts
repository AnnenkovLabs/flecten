import { z } from "zod";
import {
  GitBranchSchema,
  GitResultSchema,
  type GitRun,
  GitStatusSchema,
  type PullAct,
  PullDetailSchema,
  PullLinksSchema,
  PullSchema,
  type GitEvent as SharedGitEvent,
} from "../../../../shared/git";
import { requestAgent } from "../desktop";

export type GitEvent = SharedGitEvent;
type Chat = { sessionId?: string };
type PullOf = { sessionId: string; number: number };
type Inputs = {
  "git.status": Chat & { fetch?: boolean };
  "git.run": Omit<GitRun, "type">;
  "git.cancel": { actionId: string };
  "git.branches": Chat;
  "git.switch": Chat & { branch: string; create?: boolean };
  "sandboxes.create": { label?: string };
  "pulls.links": object;
  "pulls.list": Chat & {
    state?: "open" | "closed" | "merged" | "all";
    involvement?: "all" | "authored" | "reviewing";
    query?: string;
  };
  "pulls.get": Chat & { number: number };
  "pulls.act": PullAct;
  "pulls.link": PullOf;
  "pulls.unlink": PullOf;
  "pulls.watch": PullOf & { watching: boolean };
  "pulls.checkout": Chat & { number: number; worktree: boolean };
};
type FilesGit = { type: "files.git"; requestId: string } & (
  | { action: "status" }
  | { action: "diff"; path: string; staged: boolean }
  | { action: "stage" | "unstage"; path: string }
  | { action: "commit"; message: string }
);
export type GitCommand =
  | FilesGit
  | { [K in keyof Inputs]: { type: K; requestId: string } & Inputs[K] }[keyof Inputs];

const status = z.object({ gitStatus: GitStatusSchema });
const links = z.object({ pullLinks: PullLinksSchema });
const detail = z.object({ pullDetail: PullDetailSchema });
const responses = {
  "git.status": status,
  "git.run": z.object({ gitResult: GitResultSchema }),
  "git.cancel": z.object({}),
  "git.branches": z.object({ branches: z.array(GitBranchSchema) }),
  "git.switch": status,
  "sandboxes.create": z.object({ sessionId: z.string() }),
  "pulls.links": links,
  "pulls.list": z.object({ pulls: z.array(PullSchema) }),
  "pulls.get": detail,
  "pulls.act": detail,
  "pulls.link": links,
  "pulls.unlink": links,
  "pulls.watch": links,
  "pulls.checkout": status.extend({ sessionId: z.string().optional() }),
};
/** Hooks of the project run inside a commit, and a first checkout copies the whole tree. */
const timeouts: Partial<Record<keyof Inputs, number>> = {
  "git.run": 20 * 60_000,
  // Checkout and setup, a minute more than the daemon waits for them.
  "sandboxes.create": 36 * 60_000,
  // A new worktree is checked out and set up (33 min) before gh and the fetch (5 min each).
  "pulls.checkout": 45 * 60_000,
};

export async function callGit<K extends keyof Inputs>(type: K, input: Inputs[K]) {
  const command = { type, ...input } as Parameters<typeof requestAgent>[0];
  return responses[type].parse(await requestAgent(command, timeouts[type])) as z.output<
    (typeof responses)[K]
  >;
}
