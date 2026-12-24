import type { PermissionRequest } from "../../security/types";
import type { ToolContext } from "../types";

/**
 * The normal approval card, for a step inside a browser tool. A rule or the full mode that
 * already allows it lets it go on without a question; only a refusal ends the call.
 */
export async function approve(
  context: ToolContext,
  operation: Pick<PermissionRequest, "tool" | "action" | "target" | "risks">,
): Promise<void> {
  const engine = context.permissions;
  if (!engine)
    throw new Error("This needs the person's approval, and there is no way to ask here.");
  const request: PermissionRequest = {
    ...operation,
    cwd: context.cwd,
    sessionId: context.approvalSessionId ?? context.sessionId,
    safety: "unbounded",
    humanOnly: true,
  };
  const decision = engine.decide(request);
  if (decision.policy === "deny") throw new Error(decision.reason);
  if (decision.policy !== "ask") return;
  if (!context.approvals || !decision.approvalId)
    throw new Error("This needs the person's approval, and there is no way to ask here.");
  const outcome = await context.approvals.wait(
    {
      id: decision.approvalId,
      request,
      reason: decision.reason,
      ...(context.callId ? { callId: context.callId } : {}),
    },
    context.signal,
    engine,
  );
  if (outcome.choice === "deny") throw new Error("The person did not approve this.");
}
