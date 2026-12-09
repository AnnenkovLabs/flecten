import { afterEach, describe, expect, spyOn, test } from "bun:test";
import { HarnessConfigSchema } from "../../src/config/schema";
import { createAnthropic } from "../../src/providers/anthropic";
import { createGemini } from "../../src/providers/gemini";
import { createOpenAiChat } from "../../src/providers/openai-chat";
import { buildResponsesBody } from "../../src/providers/openai-responses-body";
import { createProvider } from "../../src/providers/registry";
import { orderToolsForCache } from "../../src/providers/tool-order";
import type { ModelRequest, ToolSchema } from "../../src/providers/types";
import type { ProviderProtection } from "../../src/security/provider-protection";
import { collect, request, servers, stopServers } from "../helpers/provider-adapters";
import { runtime } from "../helpers/runtime";

const protections: ProviderProtection[] = [];

afterEach(() => {
  stopServers();
  for (const protection of protections.splice(0)) protection.vault.dispose();
});

function sseServer(
  frames: string[],
  onRequest?: (body: Record<string, unknown>, headers: Headers) => void,
): string {
  const server = Bun.serve({
    port: 0,
    async fetch(req) {
      if (onRequest) onRequest((await req.json()) as Record<string, unknown>, req.headers);
      return new Response(`${frames.join("\n\n")}\n\n`, {
        headers: { "content-type": "text/event-stream" },
      });
    },
  });
  servers.push(server);
  return `http://127.0.0.1:${server.port}`;
}

function tool(name: string, deferLoading?: boolean): ToolSchema {
  return {
    name,
    description: `${name} desc`,
    parameters: { type: "object", properties: {} },
    ...(deferLoading ? { deferLoading } : {}),
  };
}

describe("OpenRouter Claude tool-turn cache breakpoints and 1h TTL", () => {
  test("places breakpoint #2 on previous tool turn instead of falling back to turn 1 user message", async () => {
    let sentBody: Record<string, unknown> = {};
    const url = sseServer(
      ['data: {"choices":[{"delta":{"content":"ok"},"finish_reason":"stop"}]}', "data: [DONE]"],
      (parsed) => {
        sentBody = parsed;
      },
    );
    const provider = createOpenAiChat(runtime(`${url}/v1`, { promptCacheTtl: "1h" }, "openrouter"));
    const req: ModelRequest = {
      ...request(),
      model: "anthropic/claude-sonnet-4",
      system: "STATIC",
      systemDynamic: "DYNAMIC",
      tools: [tool("mcp_z"), tool("read"), tool("write"), tool("mcp_a")],
      messages: [
        { role: "user", content: "turn 1 prompt" },
        {
          role: "assistant",
          content: "",
          reasoning: "",
          toolCalls: [
            { id: "c1a", name: "read", args: {} },
            { id: "c1b", name: "read", args: {} },
          ],
        },
        { role: "tool", toolCallId: "c1a", name: "read", content: "result 1a" },
        { role: "tool", toolCallId: "c1b", name: "read", content: "result 1b" },
        {
          role: "assistant",
          content: "",
          reasoning: "",
          toolCalls: [
            { id: "c2a", name: "read", args: {} },
            { id: "c2b", name: "read", args: {} },
          ],
        },
        { role: "tool", toolCallId: "c2a", name: "read", content: "result 2a" },
        { role: "tool", toolCallId: "c2b", name: "read", content: "result 2b" },
      ],
    };

    await collect(provider.stream(req, new AbortController().signal));

    const expectedControl = { type: "ephemeral", ttl: "1h" };
    const messages = sentBody.messages as Array<{ role: string; content: unknown }>;
    expect(messages[0]?.content).toEqual([
      { type: "text", text: "STATIC", cache_control: expectedControl },
      { type: "text", text: "DYNAMIC" },
    ]);

    const tools = sentBody.tools as Array<{ function: { name: string }; cache_control?: unknown }>;
    expect(tools.map((entry) => entry.function.name)).toEqual(["read", "write", "mcp_a", "mcp_z"]);
    expect(tools[1]?.cache_control).toEqual(expectedControl);
    expect(tools[3]?.cache_control).toBeUndefined();

    // Index shift +1 because messages[0] is system.
    expect(messages[1]?.content).toBe("turn 1 prompt");
    expect(messages[3]?.content).toBe("result 1a");
    expect(messages[4]?.content).toEqual([
      { type: "text", text: "result 1b", cache_control: expectedControl },
    ]);
    expect(messages[6]?.content).toBe("result 2a");
    expect(messages[7]?.content).toEqual([
      { type: "text", text: "result 2b", cache_control: expectedControl },
    ]);
  });
});

describe("deterministic tool ordering, OpenAI cache retention, Gemini prefix, and Anthropic defer_loading", () => {
  test("orderToolsForCache partitions static before sorted dynamic tools", () => {
    expect(orderToolsForCache([])).toEqual({ orderedTools: [], cacheToolIndex: -1 });
    const mixed = orderToolsForCache([
      tool("mcp_z"),
      tool("read"),
      tool("deferred_b", true),
      tool("write"),
      tool("mcp_a"),
    ]);
    expect(mixed.orderedTools.map((entry) => entry.name)).toEqual([
      "read",
      "write",
      "deferred_b",
      "mcp_a",
      "mcp_z",
    ]);
    expect(mixed.cacheToolIndex).toBe(1);

    const dynamicOnly = orderToolsForCache([tool("mcp_z"), tool("mcp_a")]);
    expect(dynamicOnly.orderedTools.map((entry) => entry.name)).toEqual(["mcp_a", "mcp_z"]);
    expect(dynamicOnly.cacheToolIndex).toBe(1);
  });

  test("OpenAI Responses orders tools deterministically and emits prompt_cache_retention only for 1h TTL on direct OpenAI", () => {
    const tools = [tool("mcp_z"), tool("read"), tool("write"), tool("mcp_a")];
    const direct1h = buildResponsesBody(
      { ...request(), tools },
      runtime(
        "https://api.openai.com/v1",
        { protocol: "openai-responses", promptCacheTtl: "1h" },
        "openai",
      ),
      () => {},
    );
    expect((direct1h.tools as Array<{ name: string }>).map((t) => t.name)).toEqual([
      "read",
      "write",
      "mcp_a",
      "mcp_z",
    ]);
    expect(direct1h.prompt_cache_retention).toBe("24h");

    const directDefault = buildResponsesBody(
      { ...request(), tools },
      runtime("https://api.openai.com/v1", { protocol: "openai-responses" }, "openai"),
      () => {},
    );
    expect(directDefault.prompt_cache_retention).toBeUndefined();

    const openRouter1h = buildResponsesBody(
      { ...request(), tools },
      runtime(
        "https://openrouter.ai/api/v1",
        { protocol: "openai-responses", promptCacheTtl: "1h" },
        "openrouter",
      ),
      () => {},
    );
    expect(openRouter1h.prompt_cache_retention).toBeUndefined();
  });

  test("OpenAI Chat emits prompt_cache_retention: 24h for 1h TTL on direct OpenAI and omits it on OpenRouter", async () => {
    const seen: Record<string, unknown>[] = [];
    const url = sseServer(
      ['data: {"choices":[{"delta":{"content":"ok"},"finish_reason":"stop"}]}', "data: [DONE]"],
      (parsed) => seen.push(parsed),
    );
    const tools = [tool("mcp_b"), tool("read"), tool("mcp_a")];

    await collect(
      createOpenAiChat(runtime(`${url}/v1`, { promptCacheTtl: "1h" }, "openai")).stream(
        { ...request(), tools },
        new AbortController().signal,
      ),
    );
    await collect(
      createOpenAiChat(runtime(`${url}/v1`, {}, "openai")).stream(
        { ...request(), tools },
        new AbortController().signal,
      ),
    );
    await collect(
      createOpenAiChat(runtime(`${url}/v1`, { promptCacheTtl: "1h" }, "openrouter")).stream(
        { ...request(), tools },
        new AbortController().signal,
      ),
    );

    expect(seen[0]?.prompt_cache_retention).toBe("24h");
    const firstTools = seen[0]?.tools as Array<{ function: { name: string } }> | undefined;
    expect(firstTools?.map((entry) => entry.function.name)).toEqual(["read", "mcp_a", "mcp_b"]);
    expect(seen[1]?.prompt_cache_retention).toBeUndefined();
    expect(seen[2]?.prompt_cache_retention).toBeUndefined();
  });

  test("Gemini splits static/dynamic systemInstruction parts and orders functionDeclarations", async () => {
    let body: Record<string, unknown> = {};
    const url = sseServer(
      [
        `data: ${JSON.stringify({
          candidates: [{ content: { parts: [{ text: "ok" }] }, finishReason: "STOP" }],
        })}`,
      ],
      (parsed) => {
        body = parsed;
      },
    );
    const provider = createGemini(runtime(`${url}/v1beta`, { protocol: "gemini" }, "google"));
    await collect(
      provider.stream(
        {
          ...request(),
          system: "STATIC_SYS",
          systemDynamic: "DYNAMIC_ENV",
          tools: [tool("mcp_z"), tool("read"), tool("write"), tool("mcp_a")],
        },
        new AbortController().signal,
      ),
    );

    expect(body.systemInstruction).toEqual({
      parts: [{ text: "STATIC_SYS" }, { text: "DYNAMIC_ENV" }],
    });
    const decls = (body.tools as Array<{ functionDeclarations: Array<{ name: string }> }>)[0]
      ?.functionDeclarations;
    expect(decls?.map((entry) => entry.name)).toEqual(["read", "write", "mcp_a", "mcp_z"]);
  });

  test("Anthropic sends advanced-tool-use beta header only when deferLoading tools are present", async () => {
    const betas: Array<string | null> = [];
    const url = sseServer(
      [
        'event: message_start\ndata: {"type":"message_start","message":{"usage":{"input_tokens":1}}}',
        'event: message_stop\ndata: {"type":"message_stop"}',
      ],
      (_parsed, headers) => {
        betas.push(headers.get("anthropic-beta"));
      },
    );
    const provider = createAnthropic(runtime(url, { protocol: "anthropic-messages" }, "anthropic"));

    await collect(
      provider.stream(
        { ...request(), tools: [tool("read"), tool("mcp_extra", true)] },
        new AbortController().signal,
      ),
    );
    await collect(
      provider.stream({ ...request(), tools: [tool("read")] }, new AbortController().signal),
    );

    expect(betas[0]).toContain("advanced-tool-use-2025-11-20");
    expect(betas[1] ?? "").not.toContain("advanced-tool-use-2025-11-20");
  });
});

describe("ProviderProtection single-pass request masking", () => {
  test("masks message and extraBody secrets without double-walking the request payload", async () => {
    const secret = "fixture-single-pass-secret-998877";
    const extraSecret = "fixture-extra-body-secret-665544";
    const bodies: string[] = [];
    const authHeaders: string[] = [];
    const server = Bun.serve({
      port: 0,
      async fetch(req) {
        bodies.push(await req.text());
        authHeaders.push(req.headers.get("authorization") ?? "");
        return new Response(
          'data: {"choices":[{"delta":{"content":"OK"},"finish_reason":"stop"}]}\n\ndata: [DONE]\n\n',
          { headers: { "content-type": "text/event-stream" } },
        );
      },
    });
    servers.push(server);

    const config = HarnessConfigSchema.parse({
      useDefaults: false,
      provider: "relay",
      model: "model",
      providers: {
        relay: {
          protocol: "openai-chat",
          baseUrl: `http://127.0.0.1:${server.port}/v1`,
          apiKey: secret,
          extraBody: { note: `TOKEN=${extraSecret}` },
          models: { model: {} },
          protection: { enabled: true },
        },
      },
    });
    const active = createProvider(config).provider;
    if (!active.protection) throw new Error("Expected protection on provider");
    protections.push(active.protection);

    const spy = spyOn(active.protection.vault, "protect");
    await collect(
      active.stream(
        {
          model: "model",
          system: "system",
          messages: [{ role: "user", content: `PASSWORD=${secret}` }],
          tools: [],
          maxTokens: 100,
        },
        new AbortController().signal,
      ),
    );

    expect(bodies[0]).not.toContain(secret);
    expect(bodies[0]).not.toContain(extraSecret);
    expect(bodies[0]).toContain("[[secret_");
    expect(authHeaders[0]).toBe(`Bearer ${secret}`);

    // Outgoing request should be walked once (protection.request), not re-walked on the serialized body.
    // Remaining calls are only for incoming stream events (usage/done bundle).
    const requestWalks = spy.mock.calls.filter(([arg]) => {
      if (typeof arg !== "object" || arg === null) return false;
      return "messages" in arg;
    });
    expect(requestWalks).toHaveLength(1);
    spy.mockRestore();
  });
});
