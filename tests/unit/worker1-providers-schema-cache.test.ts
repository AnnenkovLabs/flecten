import { afterEach, describe, expect, test } from "bun:test";
import { PromptStability } from "../../src/app/prompt-stability";
import type { SystemPrompt } from "../../src/app/session-config";
import { createAnthropic } from "../../src/providers/anthropic";
import { buildAnthropicBody } from "../../src/providers/anthropic-body";
import { createGemini } from "../../src/providers/gemini";
import { createOpenAiChat } from "../../src/providers/openai-chat";
import { createOpenAiResponses } from "../../src/providers/openai-responses";
import {
  buildResponsesBody,
  stripOrphanReasoningItems,
} from "../../src/providers/openai-responses-body";
import {
  anthropicSchema,
  geminiSchema,
  openaiSchema,
  strictSchema,
} from "../../src/providers/schema";
import { builtinTools } from "../../src/tools/builtin";
import { ToolRegistry } from "../../src/tools/registry";
import { isObject } from "../../src/util/json";
import { collect, request, servers, stopServers } from "../helpers/provider-adapters";
import { runtime } from "../helpers/runtime";

afterEach(stopServers);

const FORBIDDEN_GEMINI_KEYS = new Set([
  "additionalProperties",
  "patternProperties",
  "unevaluatedProperties",
  "propertyNames",
  "exclusiveMinimum",
  "exclusiveMaximum",
  "multipleOf",
  "examples",
  "prefixItems",
  "readOnly",
  "writeOnly",
  "deprecated",
  "minProperties",
  "maxProperties",
  "contentMediaType",
  "contentEncoding",
  "$schema",
  "$defs",
  "definitions",
  "$ref",
  "const",
  "oneOf",
]);

function assertValidGeminiSchema(node: unknown, path = "$"): void {
  if (Array.isArray(node)) {
    for (let idx = 0; idx < node.length; idx += 1) {
      assertValidGeminiSchema(node[idx], `${path}[${idx}]`);
    }
    return;
  }
  if (!isObject(node)) return;
  for (const key of Object.keys(node)) {
    if (FORBIDDEN_GEMINI_KEYS.has(key)) {
      throw new Error(`Forbidden Gemini schema key "${key}" at ${path}`);
    }
  }
  if (node.type === "null") throw new Error(`Invalid type "null" at ${path}`);
  if (Array.isArray(node.anyOf) && node.nullable === true) {
    throw new Error(`Invalid { nullable: true, anyOf } at ${path}`);
  }
  if (node.type === "array" && !isObject(node.items)) {
    throw new Error(`Array missing object items at ${path}`);
  }
  if (Array.isArray(node.enum)) {
    if (node.type !== "string") throw new Error(`Non-string enum type at ${path}`);
    for (const v of node.enum) {
      if (typeof v !== "string") throw new Error(`Non-string enum value at ${path}`);
    }
  }
  if (typeof node.format === "string") {
    const allowed =
      node.type === "string"
        ? ["enum", "date-time"]
        : node.type === "number" || node.type === "integer"
          ? ["int32", "int64", "float", "double"]
          : [];
    if (!allowed.includes(node.format)) {
      throw new Error(
        `Unsupported Gemini format "${node.format}" for ${String(node.type)} at ${path}`,
      );
    }
  }
  for (const [k, v] of Object.entries(node)) {
    if (k === "properties" && isObject(v)) {
      for (const [prop, sub] of Object.entries(v)) {
        assertValidGeminiSchema(sub, `${path}.properties.${prop}`);
      }
    } else if (k === "items" || k === "anyOf") {
      assertValidGeminiSchema(v, `${path}.${k}`);
    }
  }
}

describe("A1: Gemini appendPart thoughtSignature & functionCall", () => {
  test("preserves both functionCall and thoughtSignature and never concatenates signatures", async () => {
    const server = Bun.serve({
      port: 0,
      fetch() {
        const sse = [
          `data: ${JSON.stringify({ candidates: [{ content: { parts: [{ text: "step1", thought: true, thoughtSignature: "SIG_A" }] } }] })}`,
          `data: ${JSON.stringify({ candidates: [{ content: { parts: [{ text: "step2", thought: true, thoughtSignature: "SIG_B" }] } }] })}`,
          `data: ${JSON.stringify({
            candidates: [
              {
                content: {
                  parts: [
                    {
                      functionCall: { id: "fc1", name: "read", args: { path: "a.ts" } },
                      thoughtSignature: "FC_SIG",
                    },
                  ],
                },
                finishReason: "STOP",
              },
            ],
          })}`,
          "",
        ].join("\n\n");
        return new Response(sse, { headers: { "content-type": "text/event-stream" } });
      },
    });
    servers.push(server);
    const provider = createGemini(
      runtime(`http://127.0.0.1:${server.port}/v1beta`, { protocol: "gemini" }, "google"),
    );
    const events = await collect(provider.stream(request(), new AbortController().signal));
    const providerData = events.find((e) => e.type === "provider_data");
    expect(providerData?.type).toBe("provider_data");
    const parts = (providerData as { data: { parts: Array<Record<string, unknown>> } }).data.parts;
    expect(parts).toHaveLength(2);
    expect(parts[0]).toEqual({ text: "step1step2", thought: true, thoughtSignature: "SIG_B" });
    expect(parts[1]).toEqual({
      functionCall: { id: "fc1", name: "read", args: { path: "a.ts" } },
      thoughtSignature: "FC_SIG",
    });
  });
});

describe("A2 & A10: Gemini, Anthropic, OpenAI & strict schemas", () => {
  test("geminiSchema transforms all builtinTools(false) and handles edge cases cleanly", () => {
    for (const tool of builtinTools(false)) {
      const transformed = geminiSchema(tool.parameters);
      expect(transformed.type).toBe("object");
      expect(transformed.anyOf).toBeUndefined();
      expect(transformed.oneOf).toBeUndefined();
      expect(transformed.allOf).toBeUndefined();
      assertValidGeminiSchema(transformed, tool.name);
    }

    const edge = geminiSchema({
      oneOf: [
        {
          type: "object",
          properties: {
            op: { const: "a" },
            email: { type: "string", format: "email", examples: ["x@y.z"] },
            created: { type: "string", format: "date-time" },
            count: { type: "integer", format: "int64", exclusiveMinimum: 0, multipleOf: 2 },
            badEnum: { type: "integer", enum: [1, 2, 3] },
            strEnum: { enum: [1, "two", null] },
            bareArray: { type: "array" },
            multi: { type: ["string", "number", "null"] },
          },
          required: ["op"],
        },
        {
          type: "object",
          properties: {
            op: { const: "b" },
            flag: { type: "boolean", deprecated: true, readOnly: true },
          },
          required: ["op"],
        },
      ],
    });
    expect(edge.type).toBe("object");
    expect(edge.anyOf).toBeUndefined();
    expect(edge.required).toEqual(["op"]);
    assertValidGeminiSchema(edge, "edge");
    const props = edge.properties as Record<string, Record<string, unknown>>;
    expect(props.op).toEqual({ type: "string", enum: ["a", "b"] });
    expect(props.email?.format).toBeUndefined();
    expect(props.created?.format).toBe("date-time");
    expect(props.count?.format).toBe("int64");
    expect(props.badEnum?.enum).toBeUndefined();
    expect(props.strEnum).toEqual({ type: "string", enum: ["1", "two"], nullable: true });
    expect(props.bareArray?.items).toEqual({ type: "string" });
    expect(props.multi?.nullable).toBeUndefined();
    expect(props.multi?.anyOf).toEqual([
      { type: "string", nullable: true },
      { type: "number", nullable: true },
    ]);
  });

  test("strictSchema makes omitted-required properties nullable and flattens root combinators", () => {
    const omitted = strictSchema({
      type: "object",
      properties: { a: { type: "string" }, b: { type: "number" } },
    });
    expect(omitted.strict).toBe(true);
    expect(omitted.schema.properties).toEqual({
      a: { type: ["string", "null"] },
      b: { type: ["number", "null"] },
    });
    expect(omitted.schema.required).toEqual(["a", "b"]);

    const rootUnion = {
      oneOf: [
        {
          type: "object",
          properties: { mode: { const: "x" }, xVal: { type: "string" } },
          required: ["mode", "xVal"],
        },
        {
          type: "object",
          properties: { mode: { const: "y" }, yVal: { type: "number" } },
          required: ["mode", "yVal"],
        },
      ],
    };
    for (const out of [anthropicSchema(rootUnion), openaiSchema(rootUnion)]) {
      expect(out.type).toBe("object");
      expect(out.oneOf).toBeUndefined();
      expect(out.required).toEqual(["mode"]);
      expect((out.properties as Record<string, unknown>).mode).toEqual({
        type: "string",
        enum: ["x", "y"],
      });
    }
    const strictUnion = strictSchema(rootUnion);
    expect(strictUnion.strict).toBe(true);
    expect(strictUnion.schema.type).toBe("object");
    expect(strictUnion.schema.required).toEqual(["mode", "xVal", "yVal"]);
    const sProps = strictUnion.schema.properties as Record<string, Record<string, unknown>>;
    expect(sProps.xVal?.type).toEqual(["string", "null"]);
    expect(sProps.yVal?.type).toEqual(["number", "null"]);
  });
});

describe("A3: KV-cache stability, Anthropic MCP tool prefix, and x-session-id", () => {
  test("PromptStability.stabilizeRole freezes Talker/Worker prompts across git drift", () => {
    const tools = new ToolRegistry([], {
      limits: {
        maxOutputBytes: 1000,
        maxOutputLines: 100,
        bashTimeoutMs: 1000,
        readLimitLines: 100,
      },
    });
    const mk = (git: string, extra = ""): SystemPrompt => ({
      system: `STATIC${extra}\n\n# Environment\n${git}`,
      systemParts: [{ text: `STATIC${extra}` }, { text: `# Environment\n${git}`, dynamic: true }],
      stamp: {
        version: "v1",
        base: "b1",
        hash: git,
        tokens: 10,
        maxTokens: 100,
        overBudget: false,
        parts: [],
      },
    });
    const stability = new PromptStability();
    const t1 = mk("branch: main");
    const t2 = mk("branch: main (dirty)");
    const t3 = mk("branch: main (dirty)", "\nNEW_SKILL");
    expect(stability.stabilizeRole("s1", "talker", t1, tools)).toBe(t1);
    expect(stability.stabilizeRole("s1", "talker", t2, tools)).toBe(t1);
    expect(stability.stabilizeRole("s1", "talker", t3, tools)).toBe(t3);
    stability.forget("s1");
    expect(stability.stabilizeRole("s1", "talker", t2, tools)).toBe(t2);
  });

  test("Anthropic appends MCP tools after static tools and keeps cache_control on last static tool", () => {
    const rt = runtime(
      "https://api.anthropic.com",
      { protocol: "anthropic-messages" },
      "anthropic",
    );
    const body = buildAnthropicBody(
      {
        ...request(),
        tools: [
          { name: "mcp_z_echo", description: "z", parameters: { type: "object", properties: {} } },
          { name: "read", description: "read", parameters: { type: "object", properties: {} } },
          {
            name: "tool_catalog",
            description: "cat",
            parameters: { type: "object", properties: {} },
          },
          { name: "mcp_a_ping", description: "a", parameters: { type: "object", properties: {} } },
        ],
      },
      rt,
    );
    const tools = body.tools as Array<{ name: string; cache_control?: unknown }>;
    expect(tools.map((t) => t.name)).toEqual(["read", "tool_catalog", "mcp_a_ping", "mcp_z_echo"]);
    expect(tools[1]?.cache_control).toEqual({ type: "ephemeral" });
    expect(tools[3]?.cache_control).toBeUndefined();
  });

  test("sends x-session-id header on custom hosts unless user set it", async () => {
    const seen: Record<string, string | null> = {};
    const server = Bun.serve({
      port: 0,
      fetch(req) {
        seen[new URL(req.url).pathname] = req.headers.get("x-session-id");
        if (req.url.includes("/messages")) {
          return new Response(
            'event: message_start\ndata: {"type":"message_start","message":{"usage":{"input_tokens":1}}}\n\nevent: message_stop\ndata: {"type":"message_stop"}\n\n',
            { headers: { "content-type": "text/event-stream" } },
          );
        }
        return new Response(
          'data: {"choices":[{"delta":{"content":"ok"},"finish_reason":"stop"}]}\n\ndata: [DONE]\n\n',
          { headers: { "content-type": "text/event-stream" } },
        );
      },
    });
    servers.push(server);
    const base = `http://127.0.0.1:${server.port}`;
    await collect(
      createAnthropic(runtime(base, { protocol: "anthropic-messages" }, "proxy-claude")).stream(
        { ...request(), promptCacheKey: "flecten:sess1" },
        new AbortController().signal,
      ),
    );
    await collect(
      createOpenAiChat(runtime(`${base}/v1`, { protocol: "openai-chat" }, "proxy-chat")).stream(
        { ...request(), promptCacheKey: "flecten:sess2" },
        new AbortController().signal,
      ),
    );
    expect(seen["/v1/messages"]).toBe("flecten:sess1");
    expect(seen["/v1/chat/completions"]).toBe("flecten:sess2");
  });
});

describe("A7: OpenAI Responses orphan reasoning & terminal.output backfill", () => {
  test("strips orphaned reasoning items before sending input", () => {
    const cleaned = stripOrphanReasoningItems([
      { type: "reasoning", id: "rs_orphan1" },
      { type: "reasoning", id: "rs_paired" },
      { type: "message", role: "assistant", content: [{ type: "output_text", text: "ok" }] },
      { type: "reasoning", id: "rs_trailing" },
    ]);
    expect(cleaned.map((item) => item.id ?? item.type)).toEqual(["rs_paired", "message"]);

    const rt = runtime("https://api.openai.com/v1", { protocol: "openai-responses" }, "openai");
    const body = buildResponsesBody(
      {
        ...request(),
        messages: [
          { role: "user", content: "hi" },
          {
            role: "assistant",
            content: "",
            reasoning: "thought",
            toolCalls: [],
            providerData: {
              kind: "openai-responses",
              items: [{ type: "reasoning", id: "rs_only" }],
            },
          },
          { role: "user", content: "next" },
        ],
      },
      rt,
      () => {},
    );
    expect((body.input as Array<Record<string, unknown>>).some((i) => i.type === "reasoning")).toBe(
      false,
    );
  });

  test("updates existing unclosed calls and backfills message/custom_tool_call from terminal.output", async () => {
    const server = Bun.serve({
      port: 0,
      fetch() {
        const sse = [
          'data: {"type":"response.output_item.added","output_index":0,"item":{"type":"function_call","id":"fc_1","call_id":"call_1","name":"read","arguments":""}}',
          'data: {"type":"response.completed","response":{"status":"completed","output":[{"type":"reasoning","id":"rs_1","summary":[{"text":"thinking"}]},{"type":"function_call","id":"fc_1","call_id":"call_1","name":"read","arguments":"{\\"path\\":\\"a.ts\\"}"},{"type":"custom_tool_call","id":"ct_1","call_id":"call_2","name":"apply_patch","input":"{\\"patch\\":\\"ok\\"}"},{"type":"message","id":"msg_1","role":"assistant","content":[{"type":"output_text","text":"Done"}]}]}}',
          "",
        ].join("\n\n");
        return new Response(sse, { headers: { "content-type": "text/event-stream" } });
      },
    });
    servers.push(server);
    const provider = createOpenAiResponses(
      runtime(`http://127.0.0.1:${server.port}/v1`, { protocol: "openai-responses" }, "openai"),
    );
    const events = await collect(provider.stream(request(), new AbortController().signal));
    expect(events).toContainEqual({
      type: "tool_call",
      id: "call_1",
      name: "read",
      args: { path: "a.ts" },
    });
    expect(events).toContainEqual({
      type: "tool_call",
      id: "call_2",
      name: "apply_patch",
      args: { patch: "ok" },
    });
    expect(events).toContainEqual({ type: "text", delta: "Done" });
    const pd = events.find((e) => e.type === "provider_data") as
      | { data: { items: Array<Record<string, unknown>> } }
      | undefined;
    expect(pd?.data.items.some((i) => i.type === "message" && i.id === "msg_1")).toBe(true);
  });
});
