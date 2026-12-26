import type {
  CompactionOptions,
  CompactionResult,
  Json,
  LoopOptions,
  LoopResult,
  Message,
  ModelProvider,
  ModelRequest,
  Tool,
  ToolContext,
  ToolSchema,
} from "../platform-sdk";
import type { Call, Callbacks } from "./call";
import { type ContextFields, freeze, HostProvider, toolContext, toolSet } from "./facades";
import { contracts } from "./registry";

/** What a call carries beside its input. */
export interface Live {
  provider?: Pick<ModelProvider, "id" | "model">;
  context?: ContextFields;
  tool?: Tool;
  budget?: string;
  /** The run should finish its step and stop. */
  stopped?: boolean;
}

/** The arguments of a service function as they go to the core. */
export interface Packed {
  /** Left out for the input of the running call as it came. */
  input?: unknown;
  signal?: AbortSignal | undefined;
  stop?: AbortSignal | undefined;
  callbacks?: Callbacks | undefined;
}

/** Turns the JSON of one contract into the arguments that module authors know, and back. */
export interface Adapter {
  open(call: Call, input: never, live: Live): unknown[];
  pack(args: never, call: Call | undefined): Packed;
  /** The answer of a module for the core. */
  answer?(args: never, value: never): unknown;
  /** The answer of the core for a module. */
  received?(args: never, value: never): unknown;
}

type RunInput = Json & { system: string; tools: ToolSchema[]; messages: Message[] };
type ModelInput = { request: ModelRequest; provider: string };
type ToolInput = { input: unknown };

const NO_CONTEXT: ContextFields = { sessionId: "", cwd: "", logDir: "", tools: [] };

function openRun(call: Call, input: RunInput, live: Live) {
  const { tools, messages: _messages, prompt: _prompt, sessionId: _session, ...plain } = input;
  const provider = new HostProvider(call, live.provider ?? { id: "", model: "" });
  const emit = (event: Json) => call.tell("emit", { event });
  call.budget = live.budget;
  if (live.stopped) call.stop.abort();
  call.given = { provider, emit };
  return {
    ...plain,
    provider,
    emit,
    tools: toolSet(call, tools, call.signal),
    toolContext: toolContext(call, live.context ?? NO_CONTEXT, call.signal),
    signal: call.signal,
    stopSignal: call.stop.signal,
  };
}

function packRun(options: LoopOptions | CompactionOptions, call: Call | undefined): Packed {
  const { provider, emit, tools, toolContext, signal, stopSignal, ...plain } = options;
  const callbacks: Callbacks = {
    emit: emit === call?.given.emit ? undefined : emit,
    provider: provider === call?.given.provider ? undefined : provider,
  };
  return {
    input: { ...plain, sessionId: toolContext.sessionId, tools: tools.specs() },
    signal,
    stop: stopSignal === call?.stop.signal ? undefined : stopSignal,
    callbacks,
  };
}

function replaceAll(target: Message[], messages: Message[]): Message[] {
  target.splice(0, target.length, ...messages);
  return target;
}

const agent = {
  open: (call: Call, input: RunInput, live: Live) => [
    input.prompt,
    {
      ...openRun(call, input, live),
      messages: input.messages,
      budgetExhausted: () => call.budget,
    },
  ],
  pack: ([prompt, options]: [string, LoopOptions], call: Call | undefined) => {
    const packed = packRun(options, call);
    const messages = options.messages ?? [];
    return { ...packed, input: { ...(packed.input as Json), prompt, messages } };
  },
  received: ([, options]: [string, LoopOptions], value: LoopResult) =>
    options.messages ? { ...value, messages: replaceAll(options.messages, value.messages) } : value,
};

const compact = {
  open: (call: Call, input: RunInput, live: Live) => [input.messages, openRun(call, input, live)],
  pack: ([messages, options]: [Message[], CompactionOptions], call: Call | undefined) => {
    const packed = packRun(options, call);
    return { ...packed, input: { ...(packed.input as Json), messages } };
  },
  answer: ([messages]: [Message[]], value: CompactionResult) => ({ ...value, messages }),
  received: (
    [target]: [Message[]],
    { messages, ...value }: CompactionResult & { messages: Message[] },
  ) => {
    replaceAll(target, messages);
    return value;
  },
};

const model = {
  open: (call: Call, input: ModelInput, live: Live) => {
    const request = freeze(input.request);
    const provider = new HostProvider(call, live.provider ?? { id: input.provider, model: "" });
    call.given = { input: request, provider };
    return [request, call.signal, provider];
  },
  pack: (
    [request, signal, provider]: [ModelRequest, AbortSignal, ModelProvider | undefined],
    call: Call | undefined,
  ) => {
    const other = provider !== undefined && provider !== call?.given.provider;
    const same = !other && request === call?.given.input;
    return {
      ...(same ? {} : { input: { request, provider: provider?.id ?? "" } }),
      signal,
      callbacks: other ? { provider } : undefined,
    };
  },
};

const tool = {
  open: (call: Call, input: ToolInput, live: Live) => [
    live.tool,
    input.input,
    toolContext(call, live.context ?? NO_CONTEXT, call.signal),
  ],
  pack: ([tool, input, context]: [Pick<Tool, "name">, unknown, ToolContext]) => ({
    input: {
      tool: tool.name,
      input,
      sessionId: context.sessionId,
      callId: context.callId,
      cwd: context.cwd,
    },
    signal: context.signal,
  }),
};

const storage = {
  open: (_call: Call, input: unknown) => [input],
  pack: ([request]: [unknown]) => ({ input: request }),
};

/** A service that modules defined themselves. */
const own = {
  open: (call: Call, input: unknown) => [input, call.signal],
  pack: ([input, signal]: [unknown, AbortSignal | undefined]) => ({ input, signal }),
};

const adapters = new Map<string, Adapter>([
  [contracts.agent.id, agent],
  [contracts.compact.id, compact],
  [contracts.model.id, model],
  [contracts.tool.id, tool],
  [contracts.storage.id, storage],
]);

export function adapterOf(service: string): Adapter {
  return adapters.get(service) ?? own;
}
