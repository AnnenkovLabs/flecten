import { z } from "zod";
import type { MemoryRuntime } from "../core/memory/runtime";
import type { PageRuntime } from "../core/pages/runtime";
import type { SubagentTasks } from "../core/subagents/tasks";
import type { Provenance, ToolResult } from "../core/types";
import type { PermissionEngine } from "../security/permissions";
import type { SandboxPolicy } from "../security/sandbox";
import type { ApprovalGate, PermissionAction } from "../security/types";
import type { CheckpointStore, ShellCheckpoints } from "../store/checkpoints";
import type { TerminalManager } from "../terminal/manager";
import { flattenRootObject } from "../util/schema-flatten";
import type { ReadTracker } from "./util/read-tracker";

export type ToolSource = "builtin" | "mcp" | "skill" | "module";
export type ToolLoading = "rare" | "common" | "large";

export type ToolFailureKind =
  "transient" | "validation" | "permission" | "timeout" | "aborted" | "client";

export class ToolFailure extends Error {
  readonly kind: ToolFailureKind;

  constructor(kind: ToolFailureKind, message: string, options?: ErrorOptions) {
    super(message, options);
    this.name = "ToolFailure";
    this.kind = kind;
  }
}

export function isToolFailureKind(value: unknown): value is ToolFailureKind {
  return (
    value === "transient" ||
    value === "validation" ||
    value === "permission" ||
    value === "timeout" ||
    value === "aborted" ||
    value === "client"
  );
}

export interface ToolLimits {
  maxOutputBytes: number;
  maxOutputLines: number;
  bashTimeoutMs: number;
  readLimitLines: number;
}

export interface OsSandboxContext {
  enabled: boolean;
  allowNetwork: boolean;
  workspaceRoot: string;
  envAllowlist: string[];
  writablePaths?: string[];
  readOnlyPaths?: string[];
  readDeniedPaths?: string[];
  isolated?: boolean;
}

export interface ToolContext {
  /** Runtime-only credential references for the provider that produced this call. */
  providerProtection?: import("../security/provider-protection").ProviderProtection | undefined;
  taskBudget?: import("../core/session/budget").RunBudget;
  inspectImage?: import("../core/vision").InspectImage | undefined;
  /** Set by the guarded surface executor, never read from model tool arguments. */
  invocationOrigin?: "module-surface";
  services?: import("../core/services/registry").Services | undefined;
  saveMedia?(
    parts: readonly import("../core/types").ImagePart[],
  ): Promise<import("../core/attachment-reference").AttachmentReference[]>;
  /** Nested capabilities use the same validation, permissions, hooks, cancellation and logs. */
  invokeTool?(tool: Tool, args: unknown, context?: ToolContext): Promise<ToolResult>;
  /** Resolves an active session tool (builtin, active MCP, or module) for nested calls. */
  resolveTool?(name: string): Tool | undefined;
  /** Lists active session tool names visible to nested Code Mode calls. */
  listTools?(): string[];
  callId?: string;
  subagents?: SubagentTasks;
  /** Unfinished checklist items of this run that an update left out. */
  omittedTodos?(items: readonly { content: string }[]): string[];
  childInbox?: import("../core/subagents/chat").Mailbox;
  subagentJournal?(): Promise<readonly import("../core/types").Event[]>;
  waitSignal?: AbortSignal;
  memory?: MemoryRuntime;
  /** Blocks on user answers when `ask` requests interactive input. */
  questions?: import("../../shared/question").QuestionGate;
  contextPages?: Pick<PageRuntime, "execute" | "guard">;
  sessionId: string;
  cwd: string;
  signal: AbortSignal;
  logDir: string;
  reportOutput?(text: string): void;
  /** Shows how a generated picture is coming along. Only for the interface, never for the model. */
  reportImage?(image: import("../../shared/image-generation").ImageProgress): void;
  /** Extends an active tool's inactivity deadline when streaming structured progress. */
  reportProgress?(): void;
  limits: ToolLimits;
  reads: ReadTracker;
  diagnostics?: import("./diagnostics/types").FileDiagnostics | undefined;
  permissions?: PermissionEngine;
  sandbox?: SandboxPolicy | undefined;
  /** External roots authorized for this prepared call; never supplied by model arguments. */
  authorizedExternalPaths?: string[];
  osSandbox?: OsSandboxContext | undefined;
  /** Current execution boundary, refreshed for each call and again after approval. */
  security?(): { sandbox: SandboxPolicy | undefined; osSandbox: OsSandboxContext | undefined };
  checkpoints?: CheckpointStore;
  /** Snapshots around bash, terminal and background jobs, so shell changes can be undone too. */
  shellCheckpoints?: ShellCheckpoints;
  /** Waits for the user's answer when a permission asks. */
  approvals?: ApprovalGate;
  approvalSessionId?: string;
  permissionActor?: string;
  /** Host-only original human intent. Delegated task text never supplies authority. */
  permissionIntent?: () => string | undefined;
  terminals?: TerminalManager;
  /** Host capability tied to the exact running PTY, never an arbitrary process id. */
  watchTerminal?(
    session: import("../terminal/session").TerminalSession,
    close: () => Promise<void>,
  ): (state: "finished" | "waiting_input" | "timeout") => void;
  env?: Record<string, string>;
  scratchDir?: string;
  secrets?: readonly string[];
  hashline?: boolean;
  webSearch?: import("../../shared/web-search").WebSearchConfig | undefined;
}

export interface Tool {
  name: string;
  description: string;
  parameters: Record<string, unknown>;
  schema: z.ZodType<unknown>;
  source?: ToolSource;
  mutating: boolean;
  /** Heading the tool stands under while it waits behind `tool_search`, such as `worktree`. */
  group?: string;
  /**
   * `rare` waits behind `tool_search` for every model, `common` for frontier models and small
   * context windows, `large` for small windows only.
   */
  loading?: ToolLoading;
  /** The tool that loads this one. Until then it waits, and `tool_search` does not offer it. */
  opensWith?: string;
  /** Agents of a Talker and Worker chat that get the tool. Absent: the Worker only. */
  roles?: readonly ("talker" | "worker")[];
  /** Runs Flecten itself (`src/app/agent`); never handed to subagents. */
  app?: boolean;
  /** The action a permission rule sees; null runs without a prompt. */
  permission?(args: unknown): PermissionAction | null;
  /** An effect the user should confirm even where ordinary writes are allowed. */
  risk?(args: unknown): { label: string; detail: string } | undefined;
  /** Host descriptor from a revision-trusted module manifest, never an MCP annotation. */
  permissionSafety?: "read-only";
  /** What an MCP server says of its own tool. It opens a tool while planning and grants nothing. */
  readOnlyHint?: boolean;
  timeoutMs?(args: unknown, context?: ToolContext): number;
  /** Set for tools whose output the outside world wrote; the model sees it as untrusted data. */
  provenance?(args: unknown): Provenance;
  execute(args: unknown, context: ToolContext): Promise<ToolResult>;
}

export interface ToolDefinition<T> {
  name: string;
  description: string;
  schema: z.ZodType<T>;
  /** Flat object JSON schema for provider tool definitions when `schema` is a union or refinement. */
  parametersSchema?: z.ZodType<unknown>;
  source?: ToolSource;
  mutating?: boolean;
  group?: string;
  loading?: ToolLoading;
  opensWith?: string;
  roles?: Tool["roles"];
  permission?: (args: T) => PermissionAction | null;
  risk?: (args: T) => { label: string; detail: string } | undefined;
  timeoutMs?: (args: T, context?: ToolContext) => number;
  provenance?: (args: T) => Provenance;
  execute(args: T, context: ToolContext): Promise<ToolResult>;
}

export function defineTool<T>(definition: ToolDefinition<T>): Tool {
  // Publish accepted input, not the output with every default already filled.
  const generated = z.toJSONSchema(definition.parametersSchema ?? definition.schema, {
    io: "input",
  });
  const { $schema: _schema, ...parameters } = flattenRootObject(generated);
  const { provenance, permission, risk } = definition;
  return {
    name: definition.name,
    description: definition.description,
    parameters: { ...parameters, required: parameters.required ?? [] },
    schema: definition.schema as z.ZodType<unknown>,
    source: definition.source ?? "builtin",
    mutating: definition.mutating ?? false,
    ...(definition.group ? { group: definition.group } : {}),
    ...(definition.loading ? { loading: definition.loading } : {}),
    ...(definition.opensWith ? { opensWith: definition.opensWith } : {}),
    ...(definition.roles ? { roles: definition.roles } : {}),
    ...(permission ? { permission: (args: unknown) => permission(args as T) } : {}),
    ...(risk ? { risk: (args: unknown) => risk(args as T) } : {}),
    ...(definition.timeoutMs
      ? {
          timeoutMs: (args: unknown, context?: ToolContext) =>
            definition.timeoutMs?.(args as T, context) ?? 0,
        }
      : {}),
    ...(provenance ? { provenance: (args: unknown) => provenance(args as T) } : {}),
    execute: (args, context) => definition.execute(args as T, context),
  };
}
