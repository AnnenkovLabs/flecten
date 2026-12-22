import type { PermissionRequest } from "../security/types";
import type { ToolContext } from "../tools/types";

/** Asks the person through the normal approval card; a refusal ends the call. */
export async function askPerson(
  ctx: ToolContext,
  operation: Pick<PermissionRequest, "tool" | "action" | "target" | "risks">,
) {
  const engine = ctx.permissions;
  if (!engine || !ctx.approvals)
    throw new Error("This needs the person's approval, and there is no way to ask here.");
  const request: PermissionRequest = {
    ...operation,
    cwd: ctx.cwd,
    sessionId: ctx.approvalSessionId ?? ctx.sessionId,
    safety: "unbounded",
    humanOnly: true,
  };
  const decision = engine.decide(request);
  if (decision.policy === "deny") throw new Error(decision.reason);
  if (decision.policy !== "ask") throw new Error("Ask the person in the chat first.");
  if (!decision.approvalId) throw new Error("Approval is required.");
  const outcome = await ctx.approvals.wait(
    {
      id: decision.approvalId,
      request,
      reason: decision.reason,
      ...(ctx.callId ? { callId: ctx.callId } : {}),
    },
    ctx.signal,
    engine,
  );
  if (outcome.choice === "deny") throw new Error("The person did not approve this.");
}
