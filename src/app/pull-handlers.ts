import { z } from "zod";
import { PullActSchema } from "../../shared/git";
import type { Handler } from "./server-session-handlers";
import type { AppService } from "./service-types";

export const PULL_COMMANDS = [
  "pulls.act",
  "pulls.checkout",
  "pulls.get",
  "pulls.link",
  "pulls.links",
  "pulls.list",
  "pulls.unlink",
  "pulls.watch",
] as const;
export type PullCommandType = (typeof PULL_COMMANDS)[number];

const sessionId = z.string().min(1);
const session = z.object({ sessionId: sessionId.optional() });
const pull = session.extend({ number: z.number().int().positive() });
const link = pull.extend({ sessionId });
const watch = link.extend({ watching: z.boolean() });
const checkout = pull.extend({ worktree: z.boolean() });
const list = session.extend({
  state: z.enum(["open", "closed", "merged", "all"]).default("open"),
  involvement: z.enum(["all", "authored", "reviewing"]).optional(),
  query: z.string().optional(),
});

export function pullHandlers(app: AppService): Record<PullCommandType, Handler> {
  const service = () => {
    if (!app.pulls) throw new Error("GitHub pull requests are unavailable in this runtime.");
    return app.pulls;
  };
  return {
    "pulls.links": async () => ({ pullLinks: await service().links() }),
    "pulls.list": async (command) => ({ pulls: await service().list(list.parse(command)) }),
    "pulls.get": async (command) => {
      const { number, sessionId } = pull.parse(command);
      return { pullDetail: await service().get(number, sessionId) };
    },
    "pulls.act": async (command) => ({
      pullDetail: await service().act(PullActSchema.parse(command)),
    }),
    "pulls.link": async (command) => {
      const { number, sessionId } = link.parse(command);
      return { pullLinks: await service().linkNumber(sessionId, number) };
    },
    "pulls.unlink": async (command) => {
      const { number, sessionId } = link.parse(command);
      return { pullLinks: await service().unlink(sessionId, number) };
    },
    "pulls.watch": async (command) => {
      const { number, sessionId, watching } = watch.parse(command);
      return { pullLinks: await service().watch(sessionId, number, watching) };
    },
    "pulls.checkout": (command) => {
      const { number, sessionId, worktree } = checkout.parse(command);
      return service().checkout(number, sessionId, worktree);
    },
  };
}
