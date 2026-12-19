// Mock model endpoints that enforce the documented request limits on forced tool use.
import { isObject } from "../../src/util/json";

type Body = Record<string, unknown>;

/** Keywords that the Claude API rejects in a strict schema. */
const STRICT_UNSUPPORTED = [
  "oneOf",
  "not",
  "minimum",
  "maximum",
  "exclusiveMinimum",
  "exclusiveMaximum",
  "multipleOf",
  "minLength",
  "maxLength",
  "maxItems",
  "uniqueItems",
];

function strictProblem(schema: unknown): string | undefined {
  if (!isObject(schema)) return undefined;
  for (const key of STRICT_UNSUPPORTED) if (key in schema) return `'${key}' is not supported`;
  if (schema.type === "object" && schema.additionalProperties !== false)
    return "'additionalProperties' must be explicitly set to false";
  const children = [
    ...(isObject(schema.properties) ? Object.values(schema.properties) : []),
    schema.items,
    ...(Array.isArray(schema.anyOf) ? schema.anyOf : []),
  ];
  for (const child of children) {
    const problem = strictProblem(child);
    if (problem) return problem;
  }
  return undefined;
}

export interface ClaudeLimits {
  forcedTools: boolean;
  thinkingTypes: string[];
}

export interface MockEndpoint {
  url: string;
  bodies: Body[];
  statuses: number[];
  stop(): void;
}

function endpoint(respond: (body: Body) => Response): MockEndpoint {
  const bodies: Body[] = [];
  const statuses: number[] = [];
  const server = Bun.serve({
    port: 0,
    async fetch(request) {
      const body = (await request.json()) as Body;
      bodies.push(body);
      const response = respond(body);
      statuses.push(response.status);
      return response;
    },
  });
  return {
    url: `http://127.0.0.1:${server.port}`,
    bodies,
    statuses,
    stop: () => void server.stop(true),
  };
}

const stream = (frames: string[]) =>
  new Response(frames.join(""), { headers: { "content-type": "text/event-stream" } });

const rejected = (message: string) =>
  Response.json(
    { type: "error", error: { type: "invalid_request_error", message } },
    { status: 400 },
  );

function claudeProblem(body: Body, limits: ClaudeLimits): string | undefined {
  const choice = isObject(body.tool_choice) ? body.tool_choice.type : undefined;
  const thinking = isObject(body.thinking) ? String(body.thinking.type) : undefined;
  if (!limits.forcedTools && (choice === "any" || choice === "tool"))
    return 'tool_choice: type "tool" and "any" are not supported for this model.';
  if (choice === "any" && thinking === "enabled")
    return "Thinking may not be enabled when tool_choice forces tool use.";
  if (thinking !== undefined && !limits.thinkingTypes.includes(thinking))
    return `"thinking.type.${thinking}" is not supported for this model.`;
  for (const tool of Array.isArray(body.tools) ? body.tools : []) {
    const problem = isObject(tool) && tool.strict ? strictProblem(tool.input_schema) : undefined;
    if (problem) return `tools.0.custom: ${problem}`;
  }
  return undefined;
}

/** Claude Messages endpoint: one tool call, or plain text when `answer` is a string. */
export function claudeEndpoint(
  limits: ClaudeLimits,
  answer: Record<string, unknown> | string,
): MockEndpoint {
  return endpoint((body) => {
    const problem = claudeProblem(body, limits);
    if (problem) return rejected(problem);
    const tool = Array.isArray(body.tools) && isObject(body.tools[0]) ? body.tools[0] : {};
    const event = (value: Body) => `event: ${value.type}\ndata: ${JSON.stringify(value)}\n\n`;
    const text = typeof answer === "string";
    return stream([
      event({
        type: "message_start",
        message: { id: "message", usage: { input_tokens: 10, output_tokens: 0 } },
      }),
      event({
        type: "content_block_start",
        index: 0,
        content_block: text
          ? { type: "text", text: "" }
          : { type: "tool_use", id: "call", name: tool.name, input: {} },
      }),
      event({
        type: "content_block_delta",
        index: 0,
        delta: text
          ? { type: "text_delta", text: answer }
          : { type: "input_json_delta", partial_json: JSON.stringify(answer) },
      }),
      event({ type: "content_block_stop", index: 0 }),
      event({
        type: "message_delta",
        delta: { stop_reason: text ? "end_turn" : "tool_use" },
        usage: { output_tokens: 5 },
      }),
      event({ type: "message_stop" }),
    ]);
  });
}

/** Chat Completions endpoint: `problem` names the documented rejection, if any. */
export function chatEndpoint(
  problem: (body: Body) => string | undefined,
  answer: Record<string, unknown>,
): MockEndpoint {
  return endpoint((body) => {
    const message = problem(body);
    if (message) return rejected(message);
    const tool = Array.isArray(body.tools) && isObject(body.tools[0]) ? body.tools[0] : {};
    const name = isObject(tool.function) ? tool.function.name : undefined;
    const call = {
      index: 0,
      id: "call",
      type: "function",
      function: { name, arguments: JSON.stringify(answer) },
    };
    return stream([
      `data: ${JSON.stringify({ choices: [{ delta: { tool_calls: [call] } }] })}\n\n`,
      `data: ${JSON.stringify({
        choices: [{ delta: {}, finish_reason: "tool_calls" }],
        usage: { prompt_tokens: 10, completion_tokens: 5, total_tokens: 15 },
      })}\n\n`,
      "data: [DONE]\n\n",
    ]);
  });
}
