import movingRefusal from "../../prompts/agent-tools/moving_refusal.md" with { type: "text" };
import planRefusal from "../../prompts/agent-tools/plan_refusal.md" with { type: "text" };
import type { Event } from "../core/types";
import { isReadOnlyCommand } from "./read-only-command";
import type { PermissionRequest } from "./types";

/** `plan`: a plan is being made. `move`: the chat changes its folder when its turn ends. */
export type Hold = "plan" | "move";

/** What the delegating tool may still do while a plan is made: the Worker explores under the same hold. */
const DELEGATION = new Set(["start", "steer", "stop", "kill", "resume", "restart"]);

// Chat ids are unique, and Worker and subagents ask under the id of their chat.
const held = new Map<string, Set<Hold>>();

export function setHold(sessionId: string, hold: Hold, on: boolean): void {
  const holds = held.get(sessionId) ?? new Set<Hold>();
  if (on) holds.add(hold);
  else holds.delete(hold);
  if (holds.size > 0) held.set(sessionId, holds);
  else held.delete(sessionId);
}

// The approved plan a chat is carrying out, so compaction can carry it along.
const approved = new Map<string, string>();

export function setApprovedPlan(sessionId: string, path: string | undefined): void {
  if (path) approved.set(sessionId, path);
  else approved.delete(sessionId);
}

export const approvedPlan = (sessionId: string): string | undefined => approved.get(sessionId);

/** The last word of the stored journal wins, so plan mode survives restarts and compaction. */
export function restorePlanHold(sessionId: string, events: readonly Event[]): void {
  for (let index = events.length - 1; index >= 0; index--) {
    const event = events[index];
    if (event?.type !== "plan.changed") continue;
    setHold(sessionId, "plan", event.active);
    setApprovedPlan(sessionId, event.approved);
    return;
  }
  setHold(sessionId, "plan", false);
  setApprovedPlan(sessionId, undefined);
}

export function isHeld(sessionId: string, hold: Hold): boolean {
  return held.get(sessionId)?.has(hold) ?? false;
}

function reads(request: PermissionRequest): boolean {
  const args = request.args ?? {};
  if (request.tool !== "bash" || (args.op !== undefined && args.op !== "run")) return false;
  if (args.interactive === true || args.remote || args.expectedOutputs) return false;
  return typeof args.command === "string" && isReadOnlyCommand(args.command);
}

/** Why a held chat may not do this, before any permission rule is asked. */
export function holdRefusal(request: PermissionRequest): string | undefined {
  const holds = request.sessionId ? held.get(request.sessionId) : undefined;
  if (!holds) return undefined;
  if (request.action === "mcp")
    return holds.has("plan") && !request.saysReadOnly ? planRefusal.trim() : undefined;
  if (request.action !== "write" && request.action !== "shell") return undefined;
  if (holds.has("move")) return movingRefusal.trim();
  if (request.tool === "worker" && DELEGATION.has(String(request.args?.operation)))
    return undefined;
  return reads(request) ? undefined : planRefusal.trim();
}
