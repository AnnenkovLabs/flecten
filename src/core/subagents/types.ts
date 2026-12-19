import type { ZodType } from "zod";
import type { PermissionEngine } from "../../security/permissions";
import type { PermissionRule } from "../../security/types";
import type { Message, ToolCall, Usage } from "../types";
import type { LeafSessionEvent } from "../types/event";

export type SubagentPermissions = readonly PermissionRule[];

export interface SubagentBudget {
  maxTurns?: number | undefined;
  maxTokens?: number | undefined;
  maxCost?: number;
}

export type SubagentUsage = Usage & { cost?: number };

export interface SubagentSpec {
  id: string;
  name: string;
  description: string;
  systemPrompt: string;
  allowedTools: readonly string[];
  provider?: string;
  model?: string;
  permissions: SubagentPermissions;
  budget: SubagentBudget;
  resultSchema: ZodType;
  /** `worktree` runs the subagent in its own git worktree of the project. */
  isolation?: "worktree";
  source?: "builtin" | "definition";
  sourcePath?: string;
}

export interface SubagentChildRequest {
  taskBudget?: import("../session/budget").RunBudget;
  /** Host-owned model of the invoking role, used only when this type has no override. */
  parentModel?: import("../../../shared/model-choice").ModelChoice;
  /** Only Flash passes to a child: its parent already shapes the rest into the assignment. */
  difficulty?: "flash";
  /** Time the parent has left; the child cannot outlast it. */
  clock?: import("../session/run-clock").RunClock;
  chat?: import("./chat").ChildChat;
  onEvent?: (event: LeafSessionEvent) => void;
  parentPermissions?: PermissionEngine;
  parentApprovals?: import("../../security/types").ApprovalGate;
  approvalSessionId?: string;
  parentReads?: import("../../tools/util/read-tracker").ReadTracker;
  permissionIntent?: import("../../tools/types").ToolContext["permissionIntent"];
  parentAuthorize?: (toolName: string) => string | undefined;
  /** Folder the invoking session works in, with what is bound to it. A child works there too. */
  parentFolder?: {
    cwd: string;
    checkpoints?: import("../../tools/types").ToolContext["checkpoints"];
    shellCheckpoints?: import("../../tools/types").ToolContext["shellCheckpoints"];
    security?: import("../../tools/types").ToolContext["security"];
    env?: Record<string, string> | undefined;
  };
  spec: SubagentSpec;
  systemPrompt: string;
  messages: Message[];
  allowedTools: readonly string[];
  permissions: SubagentPermissions;
  budget: SubagentBudget;
  parentContext?: string;
  signal: AbortSignal;
}

export interface SubagentChildResult {
  text: string;
  usage: SubagentUsage;
  toolCalls?: readonly ToolCall[];
  /** Actual model turns, independent of the number of parallel tool calls. */
  turns?: number;
  error?: string;
}

export type SubagentChildRunner = (request: SubagentChildRequest) => Promise<SubagentChildResult>;

export interface SubagentRunOptions {
  chat?: import("./chat").ChildChat;
  onEvent?: (event: LeafSessionEvent) => void;
  runChild: SubagentChildRunner;
  signal?: AbortSignal;
  parentContext?: string;
}

export interface SubagentRunResult {
  ok: boolean;
  summary: string;
  data?: unknown;
  usage: SubagentUsage;
  error?: string;
}
