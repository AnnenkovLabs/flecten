import { harnessServices } from "../core/services/contracts";
import { ServiceToolResultSchema } from "../core/services/validation";
import type { Message, ToolCall, ToolResult } from "../core/types";
import type { ModelRequest, ToolSchema } from "../providers/types";
import { isObject } from "../util/json";
import { ToolExecutionDeadline } from "./execution-deadline";
import { writeToolLog } from "./logs";
import { repairToolInput, resolveToolAlias } from "./repair";
import {
  abortedResult,
  resultFailureKind,
  retryAttempts,
  thrownFailureKind,
  toolRetryDelay,
  waitForRetry,
} from "./retry";
import {
  loadTools,
  notLoadedResult,
  restoredToolLoads,
  TOOL_SEARCH,
  ToolLoadSchema,
  toolSearchTool,
  waitsFor,
} from "./tool-search";
import type { Tool, ToolContext, ToolLimits, ToolLoading, ToolSource } from "./types";

export interface ToolRegistryOptions {
  limits: ToolLimits;
  /** MCP and `rare` tools wait behind `tool_search` in this registry. */
  deferred?: boolean;
  /** The last loading level that waits for this model; `rare` by default. */
  waitsUpTo?: ToolLoading;
  /** Tool names omitted from provider tool schemas while remaining resolvable for policy checks. */
  hidden?: ReadonlySet<string>;
  authorize?(tool: Tool, context: ToolContext): string | undefined;
  /** Descriptions sent in place of the current ones, by tool name. */
  texts?: ReadonlyMap<string, string>;
}

type PreparedInput = { tool: Tool; input: Record<string, unknown>; repaired: boolean };
export type PreparedCall = { call: ToolCall; error?: never } | { error: ToolResult; call?: never };

function freezeInput(value: unknown): void {
  if (value === null || typeof value !== "object" || Object.isFrozen(value)) return;
  for (const child of Object.values(value)) freezeInput(child);
  Object.freeze(value);
}

function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

function toSpec({ name, description, parameters }: Tool): ToolSchema {
  return { name, description, parameters };
}

export class ToolRegistry {
  readonly #tools = new Map<string, Tool>();
  /** Loaded waiting tools, in the order they were loaded. */
  readonly #loaded = new Set<string>();
  readonly #hidden: ReadonlySet<string>;
  readonly deferred: boolean;
  readonly waitsUpTo: ToolLoading;
  readonly #prepared = new WeakMap<ToolCall, PreparedInput>();
  #limits: ToolLimits;
  readonly #authorize: ToolRegistryOptions["authorize"];
  readonly #texts: ReadonlyMap<string, string>;

  constructor(tools: Tool[], options: ToolRegistryOptions) {
    this.#limits = options.limits;
    this.deferred = options.deferred ?? false;
    this.waitsUpTo = options.waitsUpTo ?? "rare";
    this.#hidden = options.hidden ? new Set(options.hidden) : new Set();
    this.#authorize = options.authorize;
    this.#texts = options.texts ?? new Map();
    for (const tool of tools) {
      // Each registry makes its own, listing what waits in it.
      if (tool.name === TOOL_SEARCH) continue;
      if (this.#tools.has(tool.name)) {
        throw new Error(`tool already registered: ${tool.name}`);
      }
      // A registry may customize metadata without changing another registry's definition.
      this.#tools.set(tool.name, this.#worded(tool));
    }
    const shown = this.list().filter((tool) => !this.#hidden.has(tool.name));
    // What another tool opens is loaded by that tool, so `tool_search` does not offer it.
    const waiting = shown.filter((tool) => this.waits(tool.name) && !tool.opensWith);
    if (!waiting.length) return;
    const ready = new Set(shown.flatMap((tool) => (this.waits(tool.name) ? [] : [tool.name])));
    this.#tools.set(TOOL_SEARCH, this.#worded(toolSearchTool(waiting, ready, this.#loaded)));
  }

  #worded(tool: Tool): Tool {
    return { ...tool, description: this.#texts.get(tool.name) ?? tool.description };
  }

  #derive(
    tools: Tool[],
    hidden: ReadonlySet<string> = this.#hidden,
    waitsUpTo = this.waitsUpTo,
    texts = this.#texts,
  ): ToolRegistry {
    const scoped = new ToolRegistry(tools, {
      limits: this.#limits,
      deferred: this.deferred,
      waitsUpTo,
      hidden,
      texts,
      ...(this.#authorize ? { authorize: this.#authorize } : {}),
    });
    scoped.load(this.#loaded);
    return scoped;
  }

  /** A fresh view prevents one chat or role from inheriting another's loaded tools. */
  forSession(messages: readonly Message[]): ToolRegistry {
    if (!this.deferred && !this.list().some((tool) => tool.opensWith)) return this;
    const scoped = this.#derive(this.list());
    scoped.#loaded.clear();
    scoped.load(restoredToolLoads(messages));
    return scoped;
  }

  /** The same registry for a model that leaves these tools waiting. */
  forModel(waitsUpTo: ToolLoading): ToolRegistry {
    if (!this.deferred || waitsUpTo === this.waitsUpTo) return this;
    return this.#derive(this.list(), this.#hidden, waitsUpTo);
  }

  /** The same registry with these descriptions; what the tools do follows the current state. */
  keepTexts(texts: ReadonlyMap<string, string>): ToolRegistry {
    if ([...texts].every(([name, text]) => (this.get(name)?.description ?? text) === text))
      return this;
    return this.#derive(this.list(), this.#hidden, this.waitsUpTo, texts);
  }

  /** Whether the tool is sent to the model only after it loads it. */
  waits(name: string): boolean {
    const tool = this.#tools.get(name);
    if (!tool) return false;
    if (tool.opensWith) return this.#tools.has(tool.opensWith);
    return this.deferred && waitsFor(tool, this.waitsUpTo);
  }

  /** Waiting and not loaded yet, so it cannot be called. */
  unloaded(name: string): boolean {
    return this.waits(name) && !this.#loaded.has(name) && !this.#hidden.has(name);
  }

  loadedTools(): string[] {
    return [...this.#loaded];
  }

  load(names: Iterable<string>): void {
    loadTools(
      this.#loaded,
      [...names].filter((name) => this.#tools.has(name)),
    );
  }

  /** Loads what a result names: the tool a refused call asked for, or what a tool opened. */
  loadResult(result: ToolResult): void {
    const load = ToolLoadSchema.safeParse(result.data);
    if (load.success) this.load(load.data.loaded);
  }

  /** Only Flecten's own tools may open others; a failed call opens nothing. */
  loadOpened(name: string, result: ToolResult): ToolResult {
    if (result.ok && this.source(this.canonicalName(name)) === "builtin") this.loadResult(result);
    return result;
  }

  hideSpecs(excluded: ReadonlySet<string>): ToolRegistry {
    const added = [...excluded].filter((n) => this.#tools.has(n) && !this.#hidden.has(n));
    if (!added.length) return this;
    return this.#derive(this.list(), new Set([...this.#hidden, ...added]));
  }

  /** The same registry with some tool definitions rewritten, such as per-model parameter sets. */
  reshape(transform: (tool: Tool) => Tool): ToolRegistry {
    let changed = false;
    const tools = this.list().map((tool) => {
      const next = transform(tool);
      if (next !== tool) changed = true;
      return next;
    });
    return changed ? this.#derive(tools) : this;
  }

  without(excluded: ReadonlySet<string>): ToolRegistry {
    if (![...excluded].some((name) => this.#tools.has(name))) return this;
    return this.#derive(
      this.list().filter((tool) => !excluded.has(tool.name)),
      new Set([...this.#hidden].filter((name) => !excluded.has(name))),
    );
  }

  setLimits(limits: ToolLimits): void {
    this.#limits = limits;
  }

  get(name: string): Tool | undefined {
    return this.#tools.get(name);
  }

  isMutating(name: string): boolean {
    return this.#tools.get(name)?.mutating ?? false;
  }

  source(name: string): ToolSource {
    return this.#tools.get(name)?.source ?? "builtin";
  }

  canonicalName(name: string): string {
    return resolveToolAlias(name, new Set(this.#tools.keys())).name;
  }

  list(): Tool[] {
    return [...this.#tools.values()];
  }

  authorize(name: string, context: ToolContext): string | undefined {
    // Loading grants nothing, and a wrapping registry may wait on tools this one does not.
    if (name === TOOL_SEARCH) return undefined;
    const tool = this.#tools.get(this.canonicalName(name));
    return tool ? this.#authorize?.(tool, context) : `Unknown tool: ${name}`;
  }

  /** What a request carries: the ready tools, then the loaded ones, so a load only appends. */
  specs(): ToolSchema[] {
    const loaded = [...this.#loaded].flatMap((name) => {
      const tool = this.#tools.get(name);
      return tool && this.waits(name) && !this.#hidden.has(name) ? [toSpec(tool)] : [];
    });
    return [...this.staticSpecs(), ...loaded];
  }

  /** The tools a load never changes, for judging whether a prompt prefix changed. */
  staticSpecs(): ToolSchema[] {
    return this.list()
      .filter((tool) => !this.#hidden.has(tool.name) && !this.waits(tool.name))
      .map(toSpec);
  }

  waitingTools(): Tool[] {
    return this.list().filter((tool) => !this.#hidden.has(tool.name) && this.waits(tool.name));
  }

  /** Tool fields of a model request; protocols that defer natively also get every waiting tool. */
  modelTools(): Pick<ModelRequest, "tools" | "deferredTools"> {
    const waiting = this.waitingTools().map(toSpec);
    return { tools: this.specs(), ...(waiting.length ? { deferredTools: waiting } : {}) };
  }

  /** Repair and validate once, before hooks and authorization see the executable arguments. */
  prepare(call: ToolCall): PreparedCall {
    if (this.#prepared.has(call)) return { call };
    const name = this.canonicalName(call.name);
    const tool = this.#tools.get(name);
    // Preparing changes nothing: the caller loads a refused tool once the batch has run.
    if (tool && this.unloaded(tool.name)) return { error: notLoadedResult(tool) };
    if (!tool) {
      return {
        error: {
          ok: false,
          output: "",
          error: `Unknown tool: ${call.name}. Available tools: ${this.specs()
            .map((spec) => spec.name)
            .join(", ")}`,
          data: { errorKind: "unknown_tool" },
        },
      };
    }
    const repaired = repairToolInput(tool, structuredClone(call.args));
    if (repaired.correction) {
      return {
        error: {
          ok: false,
          output: "",
          error: repaired.correction,
          durationMs: 0,
          data: { errorKind: "invalid_args" },
        },
      };
    }
    // Use schema output too: defaults and transforms are part of the operation being authorized.
    const parsed = tool.schema.safeParse(repaired.input);
    if (!parsed.success || !isObject(parsed.data)) {
      return {
        error: {
          ok: false,
          output: "",
          error: "Tool arguments must produce an object",
          data: { errorKind: "invalid_args" },
        },
      };
    }
    freezeInput(parsed.data);
    const normalized = Object.freeze({ ...call, name, args: parsed.data });
    this.#prepared.set(normalized, {
      tool,
      input: parsed.data,
      repaired: name !== call.name || repaired.notes.length > 0,
    });
    return { call: normalized };
  }

  async run(call: ToolCall, context: ToolContext): Promise<ToolResult> {
    const prepared = this.prepare(call);
    if (prepared.error) {
      this.loadResult(prepared.error);
      return prepared.error;
    }
    call = prepared.call;
    const entry = this.#prepared.get(call);
    if (!entry) throw new Error("Prepared tool call is missing its input");
    const { tool, input, repaired } = entry;
    const denied = this.#authorize?.(tool, context);
    if (denied) return { ok: false, output: "", error: denied, data: { kind: "permission" } };
    const started = performance.now();
    const maxAttempts = retryAttempts(tool, call);
    let result: ToolResult = { ok: false, output: "", error: "tool did not run" };
    let attemptsTaken = 0;

    for (let attempt = 1; attempt <= maxAttempts; attempt += 1) {
      attemptsTaken = attempt;
      result = await this.#executeOnce(tool, input, { ...context, callId: call.id });
      if (context.providerProtection) result = context.providerProtection.vault.protect(result);
      if (result.ok || attempt === maxAttempts) break;
      if (context.signal.aborted) {
        result = abortedResult(result);
        break;
      }
      if (resultFailureKind(result) !== "transient") break;
      if (!(await waitForRetry(toolRetryDelay(attempt), context.signal))) {
        result = abortedResult(result);
        break;
      }
    }

    if (context.signal.aborted && !result.ok) result = abortedResult(result);

    const durationMs = Math.round(performance.now() - started);
    const log = await writeToolLog({
      toolName: tool.name,
      callId: call.id,
      text: result.output,
      logDir: context.logDir,
      limits: this.#limits,
      ...(result.fullOutputPath ? { existingPath: result.fullOutputPath } : {}),
      ...(context.secrets ? { secrets: context.secrets } : {}),
    });
    const wasTruncated = log.truncated || (isObject(result.data) && result.data.truncated === true);
    const trailer = [result.trailer, ...(wasTruncated ? [`[full output: ${log.path}]`] : [])]
      .filter((line) => line !== undefined && line.length > 0)
      .join("\n");
    const provenance = result.provenance ?? tool.provenance?.(input);
    let data = result.data;
    if (
      log.excerpt !== result.output &&
      (tool.name === "memory" || tool.name === "done" || tool.name === "module") &&
      isObject(data)
    ) {
      const { memoryReferences: _references, moduleReferences: _modules, ...retained } = data;
      data = retained;
    }
    return {
      ...result,
      output: log.excerpt,
      data,
      ...(provenance ? { provenance } : {}),
      trailer,
      fullOutputPath: log.path,
      durationMs,
      ...(attemptsTaken > 1 ? { attempts: attemptsTaken } : {}),
      ...(repaired ? { repaired: true } : {}),
    };
  }

  async #executeOnce(tool: Tool, input: unknown, context: ToolContext): Promise<ToolResult> {
    const budget = tool.timeoutMs?.(input, context) ?? this.#limits.bashTimeoutMs + 30_000;
    const timeout = new ToolExecutionDeadline(
      context.signal,
      budget > 0 ? budget : this.#limits.bashTimeoutMs + 30_000,
    );

    try {
      const scoped = timeout.scope(context);
      const execution = context.services
        ? context.services
            .invoke(
              harnessServices.tool,
              (tool, input, current) => tool.execute(input, current),
              tool,
              input,
              scoped,
            )
            .then((result) => {
              ServiceToolResultSchema.parse(result);
              return result;
            })
        : tool.execute(input, scoped);
      // ponytail: a timed-out mutation may still finish in the background; tools that matter observe the signal.
      execution.catch(() => undefined);
      const expired = new Promise<ToolResult>((resolve) => {
        const onAbort = () =>
          resolve({
            ok: false,
            output: "",
            error: context.signal.aborted
              ? "Tool aborted"
              : `Tool timed out after ${Math.round(budget / 1000)}s`,
            data: { errorKind: context.signal.aborted ? "aborted" : "timeout" },
          });
        if (timeout.signal.aborted) onAbort();
        else timeout.signal.addEventListener("abort", onAbort, { once: true });
      });
      return await Promise.race([execution, expired]);
    } catch (error) {
      const kind = thrownFailureKind(error);
      const errorCode =
        error instanceof Error && typeof (error as NodeJS.ErrnoException).code === "string"
          ? (error as NodeJS.ErrnoException).code
          : undefined;
      return {
        ok: false,
        output: "",
        error: errorMessage(error),
        ...(kind || errorCode
          ? {
              data: {
                ...(kind ? { errorKind: kind } : {}),
                ...(errorCode ? { errorCode } : {}),
              },
            }
          : {}),
      };
    } finally {
      timeout.cancel();
    }
  }
}
