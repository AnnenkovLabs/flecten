import type {
  Json,
  ModelEvent,
  ModelProvider,
  ModelRequest,
  Tool,
  ToolContext,
  ToolResult,
  ToolSchema,
  Tools,
} from "../platform-sdk";
import type { Call } from "./call";
import type { Params } from "./peer";

/** The provider of a call. A wrapper that hands on another one offers it to the core itself. */
export class HostProvider implements ModelProvider {
  readonly id: string;
  readonly model: string;

  constructor(
    readonly call: Call,
    { id, model }: Pick<ModelProvider, "id" | "model">,
  ) {
    this.id = id;
    this.model = model;
  }

  async *stream(
    request: ModelRequest,
    signal: AbortSignal,
    onRateLimit?: (attempt: number, delayMs: number) => void,
  ): AsyncIterable<ModelEvent> {
    const params = { call: this.call.id, request, rateLimit: onRateLimit !== undefined };
    const events = await this.call.ask("provider.stream", params, signal, { onRateLimit });
    yield* events as AsyncIterable<ModelEvent>;
  }
}

export interface ContextFields {
  sessionId: string;
  callId?: string;
  cwd: string;
  logDir: string;
  /** Names of the active tools. */
  tools: string[];
}

export function toolContext(call: Call, fields: ContextFields, signal: AbortSignal): ToolContext {
  const { tools, ...plain } = fields;
  return {
    ...plain,
    signal,
    reportOutput: (text) => call.tell("progress", { text }),
    reportProgress: () => call.tell("progress", {}),
    resolveTool: (name) => (tools.includes(name) ? { name } : undefined),
    invokeTool: (tool, args) => runTool(call, { name: tool.name, args }, signal),
    listTools: () => [...tools],
  };
}

export function toolSet(call: Call, schemas: ToolSchema[], signal: AbortSignal): Tools {
  return {
    specs: () => [...schemas],
    get: (name): Tool | undefined => schemas.find((schema) => schema.name === name),
    run: (toolCall) => runTool(call, { ...toolCall }, signal),
  };
}

async function runTool(call: Call, params: Json, signal: AbortSignal): Promise<ToolResult> {
  return (await call.ask("tool.run", { call: call.id, ...params }, signal)) as ToolResult;
}

/** The core and the module agree on these bytes, so a module cannot change them by accident. */
export function freeze<T>(value: T): T {
  if (value && typeof value === "object" && !Object.isFrozen(value)) {
    Object.freeze(value);
    for (const child of Object.values(value as Params)) freeze(child);
  }
  return value;
}
