import { z } from "zod";
import { GitResultSchema, GitRunSchema } from "../../shared/git";
import type { Handler } from "./server-session-handlers";
import type { AppService } from "./service";

export const GIT_COMMANDS = [
  "git.branches",
  "git.cancel",
  "git.run",
  "git.status",
  "git.switch",
] as const;
export type GitCommandType = (typeof GIT_COMMANDS)[number];

const Session = z.object({ sessionId: z.string().min(1).optional() });
const Status = Session.extend({ fetch: z.boolean().optional() });
const Switch = Session.extend({ branch: z.string().min(1), create: z.boolean().optional() });
const Cancel = z.object({ actionId: z.string().min(1).max(64) });

export function gitHandlers(app: AppService): Record<GitCommandType, Handler> {
  const git = () => {
    if (!app.git) throw new Error("Git actions are unavailable in this runtime.");
    return app.git;
  };
  return {
    "git.status": async (input) => {
      const { sessionId, fetch } = Status.parse(input);
      return { gitStatus: await git().status(sessionId, fetch) };
    },
    "git.run": async (input) => ({
      gitResult: GitResultSchema.parse(await git().run(GitRunSchema.parse(input))),
    }),
    "git.cancel": (input) => {
      git().cancel(Cancel.parse(input).actionId);
      return {};
    },
    "git.branches": async (input) => ({
      branches: await git().branches(Session.parse(input).sessionId),
    }),
    "git.switch": async (input) => {
      const { sessionId, branch, create } = Switch.parse(input);
      return { gitStatus: await git().switch(sessionId, branch, create) };
    },
  };
}
