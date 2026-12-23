import type { ToolContext } from "../../../tools/types";
import type { AgentHost } from "../host";

/** What the plan tools have in common: no prompt, and only the agent that talks to the user. */
export const PLAN_TOOL = {
  group: "plan",
  loading: "common",
  roles: ["talker"],
  permission: () => null,
} as const;

/** The chat the person knows; a Worker or subagent runs under an id of its own. */
export const chatOf = (context: ToolContext) => context.approvalSessionId ?? context.sessionId;

/** Turns plan mode on or off. `approved` names the file of a plan that is now being carried out. */
export const planningSwitch =
  (host: AgentHost) => (context: ToolContext, active: boolean, approved?: string) =>
    host.command("plan.set", {
      sessionId: chatOf(context),
      active,
      ...(approved ? { approved } : {}),
    });
