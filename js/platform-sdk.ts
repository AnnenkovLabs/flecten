import type { z } from "zod";
import type { contracts, defineService, Registrations } from "./platform/registry";

export type ServiceFunction = (...args: never[]) => unknown;

/** Two sides of a service fit when id and signature are the same. */
export interface ServiceContract<T extends ServiceFunction> {
  readonly id: string;
  readonly signature: string;
  readonly guard: (handler: T) => T;
}

/** Trusted platform code runs in a process of its own and can replace host mechanisms. */
export interface ModulePlatformHost {
  apiVersion: 1;
  workspace: string;
  moduleRoot: string;
  sessionId: string | undefined;
  /** Fires when the module is unloaded. */
  signal: AbortSignal;
  z: typeof z;
  contracts: typeof contracts;
  defineService: typeof defineService;
  services: Pick<Registrations, "provide" | "replace" | "wrap"> & {
    require<T extends ServiceFunction>(
      contract: ServiceContract<T>,
    ): (...args: Parameters<T>) => Promise<Awaited<ReturnType<T>>>;
  };
  /** Runs a setup whose cleanup runs on unload, last one first. */
  effect(
    setup: () => void | (() => void | Promise<void>) | Promise<void | (() => void | Promise<void>)>,
  ): Promise<void>;
}
/** Default-export this setup function from platform.entry. */
export type ModulePlatformSetup = (host: ModulePlatformHost) => void | Promise<void>;

/** Messages, events and requests have the fields of the session journal. */
export type Json = Record<string, unknown>;
export type Message = Json & { role: "user" | "assistant" | "tool"; content: string };
export type LoopEvent = Json & { type: string };
export type ModelEvent = Json & { type: string };
export type ModelRequest = Json & {
  model: string;
  system: string;
  messages: readonly Message[];
  tools: readonly ToolSchema[];
  maxTokens: number;
};
export type StorageRequest = Json & {
  operation: "append" | "read" | "list" | "rename" | "delete" | "fork";
};
export interface ToolSchema {
  name: string;
  description: string;
  parameters: Json;
}
export type ToolResult = Json & { ok: boolean; output: string; error?: string };
export interface Usage {
  input: number;
  output: number;
  cached: number;
  reasoning?: number;
  cacheWrite?: number;
}

export interface ModelProvider {
  readonly id: string;
  readonly model: string;
  stream(
    request: ModelRequest,
    signal: AbortSignal,
    onRateLimit?: (attempt: number, delayMs: number) => void,
  ): AsyncIterable<ModelEvent>;
}

export interface Tool extends ToolSchema {
  source?: string;
  mutating?: boolean;
}

export interface ToolContext {
  sessionId: string;
  callId?: string;
  cwd: string;
  logDir: string;
  signal: AbortSignal;
  /** Shows text on the card of the call. */
  reportOutput(text: string): void;
  /** Extends the time the call may take without output. */
  reportProgress(): void;
  /** An active tool of the session, to run with `invokeTool`. */
  resolveTool(name: string): Pick<Tool, "name"> | undefined;
  /** Runs an active tool of the session with its permissions, hooks and logs. */
  invokeTool(tool: Pick<Tool, "name">, args: unknown): Promise<ToolResult>;
  listTools(): string[];
}

/** The tools of a run, as the model gets them. */
export interface Tools {
  specs(): ToolSchema[];
  get(name: string): Tool | undefined;
  run(call: { id: string; name: string; args: unknown }): Promise<ToolResult>;
}

interface RunOptions {
  provider: ModelProvider;
  tools: Tools;
  toolContext: ToolContext;
  system: string;
  role?: "talker" | "worker";
  signal: AbortSignal;
  /** Finish the step in progress, then stop. */
  stopSignal: AbortSignal;
  emit(event: LoopEvent): void;
  contextWindow?: number;
}

export interface LoopOptions extends RunOptions {
  /** The conversation before the prompt; a driver appends to it. */
  messages: Message[];
  attachments?: Json[];
  maxTurns: number;
  maxTokens?: number;
  reasoning?: string;
  variant?: string;
  /** Text of the limit that is used up. */
  budgetExhausted(): string | undefined;
}

export interface LoopResult {
  stopReason: "done" | "end" | "stopped" | "max_turns" | "budget";
  summary: string;
  lastText: string;
  turns: number;
  usage: Usage;
  messages: Message[];
  done?: { summary: string; evidence: string[] };
}

export interface CompactionOptions extends RunOptions {
  contextWindow: number;
  workingSetTokens?: number;
  reserveTokens: number;
}

export interface CompactionResult {
  compacted: boolean;
  used: number;
  reason?: string;
}

/** The value of the operation; `append` answers null. */
export type StorageService = (request: StorageRequest) => Promise<unknown>;
export type AgentService = (prompt: string, options: LoopOptions) => Promise<LoopResult>;
export type ModelService = (
  request: ModelRequest,
  signal: AbortSignal,
  provider: ModelProvider,
) => Promise<AsyncIterable<ModelEvent>>;
/** Changes `messages` in place. */
export type CompactService = (
  messages: Message[],
  options: CompactionOptions,
) => Promise<CompactionResult>;
export type ToolService = (tool: Tool, input: unknown, context: ToolContext) => Promise<ToolResult>;
