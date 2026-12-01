import { afterEach, describe, expect, test } from "bun:test";
import { classifyFailure, RetryPolicy } from "../../src/core/goal/retry";
import { createAnthropic } from "../../src/providers/anthropic";
import { convertAnthropicMessages } from "../../src/providers/anthropic-body";
import { createGemini } from "../../src/providers/gemini";
import { postStream } from "../../src/providers/http";
import { createOpenAiChat } from "../../src/providers/openai-chat";
import { ProviderResponseError } from "../../src/providers/response";
import { isContextOverflowPayload, StreamError } from "../../src/providers/sse";
import { TransportError } from "../../src/providers/transport";
import type { ModelRequest } from "../../src/providers/types";
import { collect, request, servers, stopServers } from "../helpers/provider-adapters";
import { runtime } from "../helpers/runtime";

afterEach(stopServers);

function sseServer(frames: string[], onBody?: (body: Record<string, unknown>) => void): string {
  const server = Bun.serve({
    port: 0,
    async fetch(req) {
      if (onBody) onBody((await req.json()) as Record<string, unknown>);
      return new Response(`${frames.join("\n\n")}\n\n`, {
        headers: { "content-type": "text/event-stream" },
      });
    },
  });
  servers.push(server);
  return `http://127.0.0.1:${server.port}`;
}

describe("alias-aware unknown_tool_call", () => {
  test("allows aliased tool calls when mapped target exists in tools and rejects unmapped ones", async () => {
    const allowedUrl = sseServer([
      'data: {"choices":[{"delta":{"tool_calls":[{"index":0,"id":"c1","function":{"name":"read_file","arguments":"{\\"path\\":\\"a.ts\\"}"}}]},"finish_reason":"tool_calls"}]}',
      "data: [DONE]",
    ]);
    const provider = createOpenAiChat(runtime(`${allowedUrl}/v1`));
    const events = await collect(
      provider.stream(
        { ...request(), toolAliases: { read_file: "read" } },
        new AbortController().signal,
      ),
    );
    expect(events).toContainEqual({
      type: "tool_call",
      id: "c1",
      name: "read_file",
      args: { path: "a.ts" },
    });

    const rejectedUrl = sseServer([
      'data: {"choices":[{"delta":{"tool_calls":[{"index":0,"id":"c2","function":{"name":"read_file","arguments":"{}"}}]},"finish_reason":"tool_calls"}]}',
      "data: [DONE]",
    ]);
    const rejectedProvider = createOpenAiChat(runtime(`${rejectedUrl}/v1`));
    let caught: unknown;
    try {
      await collect(
        rejectedProvider.stream(
          { ...request(), toolAliases: { read_file: "nonexistent" } },
          new AbortController().signal,
        ),
      );
    } catch (error) {
      caught = error;
    }
    expect(caught).toBeInstanceOf(ProviderResponseError);
    expect((caught as ProviderResponseError).response.outcome).toBe("unknown_tool_call");
  });
});

describe("thinking vs reasoning_effort mutual exclusion & OpenRouter effort", () => {
  test("does not send reasoning_effort alongside thinking or enable_thinking", async () => {
    const providers = [
      { id: "deepseek", key: "thinking" },
      { id: "zai", key: "thinking" },
      { id: "moonshotai", key: "thinking" },
      { id: "alibaba", key: "enable_thinking" },
    ] as const;

    for (const entry of providers) {
      let body: Record<string, unknown> = {};
      const url = sseServer(
        ['data: {"choices":[{"delta":{"content":"ok"},"finish_reason":"stop"}]}', "data: [DONE]"],
        (parsed) => {
          body = parsed;
        },
      );
      const provider = createOpenAiChat(runtime(`${url}/v1`, {}, entry.id));
      await collect(
        provider.stream({ ...request(), reasoning: "high" }, new AbortController().signal),
      );
      expect(body[entry.key]).toBeDefined();
      expect(body.reasoning_effort).toBeUndefined();
    }
  });

  test("OpenRouter sends reasoning effort 'none' when supported and omits when disabled or unset", async () => {
    let bodyNone: Record<string, unknown> = {};
    const url1 = sseServer(
      ['data: {"choices":[{"delta":{"content":"ok"},"finish_reason":"stop"}]}', "data: [DONE]"],
      (parsed) => {
        bodyNone = parsed;
      },
    );
    const orProvider = createOpenAiChat(
      runtime(
        `${url1}/v1`,
        { models: { "no-reason": { name: "No Reason", reasoning: false } } },
        "openrouter",
      ),
    );
    await collect(
      orProvider.stream({ ...request(), reasoning: "none" }, new AbortController().signal),
    );
    expect(bodyNone.reasoning).toEqual({ effort: "none" });

    let bodyDisabled: Record<string, unknown> = {};
    const url2 = sseServer(
      ['data: {"choices":[{"delta":{"content":"ok"},"finish_reason":"stop"}]}', "data: [DONE]"],
      (parsed) => {
        bodyDisabled = parsed;
      },
    );
    const orDisabled = createOpenAiChat(
      runtime(
        `${url2}/v1`,
        { models: { "no-reason": { name: "No Reason", reasoning: false } } },
        "openrouter",
      ),
    );
    await collect(
      orDisabled.stream(
        { ...request(), model: "no-reason", reasoning: "none" },
        new AbortController().signal,
      ),
    );
    expect(bodyDisabled.reasoning).toBeUndefined();

    let bodyUnset: Record<string, unknown> = {};
    const url3 = sseServer(
      ['data: {"choices":[{"delta":{"content":"ok"},"finish_reason":"stop"}]}', "data: [DONE]"],
      (parsed) => {
        bodyUnset = parsed;
      },
    );
    await collect(
      createOpenAiChat(runtime(`${url3}/v1`, {}, "openrouter")).stream(
        request(),
        new AbortController().signal,
      ),
    );
    expect(bodyUnset.reasoning).toBeUndefined();
  });
});

describe("OpenRouter Claude system_and_3 cache breakpoints & cacheWrite usage", () => {
  test("tags system[0], last tool, and 2 trailing non-ephemeral messages while skipping ephemeral user messages", async () => {
    let sentBody: Record<string, unknown> = {};
    const url = sseServer(
      [
        'data: {"choices":[{"delta":{"content":"ok"},"finish_reason":"stop"}]}',
        'data: {"usage":{"prompt_tokens":100,"completion_tokens":10,"prompt_tokens_details":{"cached_tokens":40,"cache_write_tokens":25}}}',
        "data: [DONE]",
      ],
      (parsed) => {
        sentBody = parsed;
      },
    );
    const provider = createOpenAiChat(runtime(`${url}/v1`, {}, "openrouter"));
    const req: ModelRequest = {
      ...request(),
      model: "anthropic/claude-sonnet-4",
      system: "STATIC",
      systemDynamic: "DYNAMIC",
      tools: [
        ...request().tools,
        {
          name: "write",
          description: "write file",
          parameters: { type: "object", properties: { path: { type: "string" } } },
        },
      ],
      messages: [
        { role: "user", content: "turn 1" },
        { role: "assistant", content: "reply 1", reasoning: "", toolCalls: [] },
        { role: "user", content: "turn 2" },
        { role: "user", content: "live dictionary", ephemeral: true },
      ],
    };

    const events = await collect(provider.stream(req, new AbortController().signal));
    expect(events).toContainEqual({
      type: "usage",
      input: 100,
      output: 10,
      cached: 40,
      cacheWrite: 25,
    });

    const messages = sentBody.messages as Array<{ role: string; content: unknown }>;
    expect(messages[0]?.content).toEqual([
      { type: "text", text: "STATIC", cache_control: { type: "ephemeral" } },
      { type: "text", text: "DYNAMIC" },
    ]);
    const tools = sentBody.tools as Array<Record<string, unknown>>;
    expect(tools[0]?.cache_control).toBeUndefined();
    expect(tools[1]?.cache_control).toEqual({ type: "ephemeral" });

    expect(messages[1]?.content).toEqual([
      { type: "text", text: "turn 1", cache_control: { type: "ephemeral" } },
    ]);
    expect(messages[2]?.content).toBe("reply 1");
    expect(messages[3]?.content).toEqual([
      { type: "text", text: "turn 2", cache_control: { type: "ephemeral" } },
    ]);
    expect(messages[4]?.content).toBe("live dictionary");
  });

  test("parses cache_creation_input_tokens and omits cacheWrite when 0", async () => {
    const urlNonZero = sseServer([
      'data: {"choices":[{"delta":{"content":"ok"},"finish_reason":"stop"}]}',
      'data: {"usage":{"prompt_tokens":50,"completion_tokens":5,"cache_creation_input_tokens":12}}',
      "data: [DONE]",
    ]);
    const ev1 = await collect(
      createOpenAiChat(runtime(`${urlNonZero}/v1`)).stream(request(), new AbortController().signal),
    );
    expect(ev1).toContainEqual({ type: "usage", input: 50, output: 5, cached: 0, cacheWrite: 12 });

    const urlZero = sseServer([
      'data: {"choices":[{"delta":{"content":"ok"},"finish_reason":"stop"}]}',
      'data: {"usage":{"prompt_tokens":50,"completion_tokens":5,"cache_creation_input_tokens":0}}',
      "data: [DONE]",
    ]);
    const ev2 = await collect(
      createOpenAiChat(runtime(`${urlZero}/v1`)).stream(request(), new AbortController().signal),
    );
    const usage = ev2.find((event) => event.type === "usage");
    expect(usage).toEqual({ type: "usage", input: 50, output: 5, cached: 0 });
    expect("cacheWrite" in (usage ?? {})).toBe(false);
  });
});

describe("ephemeral user message cache preservation in Anthropic", () => {
  test("does not merge ephemeral user message into preceding tool_result and skips it for cache breakpoints", () => {
    const turn1 = convertAnthropicMessages(
      [
        { role: "user", content: "initial" },
        {
          role: "assistant",
          content: "",
          reasoning: "",
          toolCalls: [{ id: "t1", name: "read", args: { path: "a.ts" } }],
        },
        { role: "tool", toolCallId: "t1", name: "read", content: "file body" },
        { role: "user", content: "dict v1", ephemeral: true },
      ],
      true,
      "5m",
    );
    const turn2 = convertAnthropicMessages(
      [
        { role: "user", content: "initial" },
        {
          role: "assistant",
          content: "",
          reasoning: "",
          toolCalls: [{ id: "t1", name: "read", args: { path: "a.ts" } }],
        },
        { role: "tool", toolCallId: "t1", name: "read", content: "file body" },
        { role: "user", content: "dict v2 changed", ephemeral: true },
      ],
      true,
      "5m",
    );

    expect(turn1).toHaveLength(4);
    expect(turn1.slice(0, 3)).toEqual(turn2.slice(0, 3));
    expect(turn1[0]?.content).toEqual([
      { type: "text", text: "initial", cache_control: { type: "ephemeral" } },
    ]);
    expect(turn1[2]?.content).toEqual([
      {
        type: "tool_result",
        tool_use_id: "t1",
        content: "file body",
        cache_control: { type: "ephemeral" },
      },
    ]);
    expect(turn1[3]).toEqual({ role: "user", content: [{ type: "text", text: "dict v1" }] });
    expect(turn2[3]).toEqual({
      role: "user",
      content: [{ type: "text", text: "dict v2 changed" }],
    });
  });
});

describe("Anthropic and Gemini HTTP 400 / SSE context overflow classification", () => {
  test("classifies Anthropic and Gemini HTTP 400 and 200 JSON overflow errors as context_overflow", async () => {
    const cases = [
      {
        status: 400,
        body: {
          type: "error",
          error: {
            type: "invalid_request_error",
            message: "prompt is too long: 210000 tokens > 200000 maximum",
          },
        },
      },
      {
        status: 200,
        body: {
          type: "error",
          error: { type: "invalid_request_error", message: "Request has too many tokens" },
        },
      },
      {
        status: 400,
        body: {
          error: {
            code: 400,
            status: "INVALID_ARGUMENT",
            message: "The input token count exceeds the maximum number of tokens allowed.",
          },
        },
      },
      {
        status: 200,
        body: {
          error: {
            code: 400,
            status: "INVALID_ARGUMENT",
            message: "Request token count exceeds limit",
          },
        },
      },
    ];

    for (const item of cases) {
      let attempts = 0;
      const server = Bun.serve({
        port: 0,
        fetch() {
          attempts += 1;
          return new Response(JSON.stringify(item.body), {
            status: item.status,
            headers: { "content-type": "application/json" },
          });
        },
      });
      servers.push(server);

      const caught = await postStream({
        url: `http://127.0.0.1:${server.port}`,
        headers: {},
        body: {},
        signal: new AbortController().signal,
        retries: 2,
      }).catch((err: unknown) => err);

      expect(attempts).toBe(1);
      expect(caught).toBeInstanceOf(TransportError);
      expect((caught as TransportError).code).toBe("context_overflow");
      expect((caught as TransportError).providerCode).toBe("context_length_exceeded");
      expect((caught as TransportError).retryable).toBe(false);
      expect(classifyFailure(caught).kind).toBe("context");
    }
  });

  test("classifies Anthropic and Gemini SSE error frames as context_overflow", async () => {
    const anthropicUrl = sseServer([
      'event: error\ndata: {"type":"error","error":{"type":"invalid_request_error","message":"maximum context length exceeded"}}',
    ]);
    let anthropicError: unknown;
    try {
      await collect(
        createAnthropic(runtime(anthropicUrl, { protocol: "anthropic-messages" })).stream(
          request(),
          new AbortController().signal,
        ),
      );
    } catch (error) {
      anthropicError = error;
    }
    expect(anthropicError).toBeInstanceOf(StreamError);
    expect((anthropicError as StreamError).code).toBe("context_overflow");
    expect((anthropicError as StreamError).providerCode).toBe("context_length_exceeded");
    expect(classifyFailure(anthropicError).kind).toBe("context");

    const geminiUrl = sseServer([
      'data: {"error":{"code":400,"status":"INVALID_ARGUMENT","message":"The input token count (1200000) exceeds the maximum number of tokens allowed"}}',
    ]);
    let geminiError: unknown;
    try {
      await collect(
        createGemini(runtime(`${geminiUrl}/v1beta`, { protocol: "gemini" })).stream(
          request(),
          new AbortController().signal,
        ),
      );
    } catch (error) {
      geminiError = error;
    }
    expect(geminiError).toBeInstanceOf(StreamError);
    expect((geminiError as StreamError).code).toBe("context_overflow");
    expect((geminiError as StreamError).providerCode).toBe("context_length_exceeded");
    expect(classifyFailure(geminiError).kind).toBe("context");
  });

  test("classifyFailure treats error.code === context_overflow as context without inspecting message", () => {
    expect(isContextOverflowPayload(400, { error: { message: "invalid temperature" } })).toBe(
      false,
    );
    const failure = classifyFailure({
      code: "context_overflow",
      status: 400,
      message: "unrelated text",
    });
    expect(failure.kind).toBe("context");
    const policy = new RetryPolicy();
    const decision = policy.decide(failure);
    expect(decision.retry).toBe(true);
    expect(decision.compact).toBe("half");

    expect(classifyFailure({ status: 400, message: "prompt is too long" }).kind).toBe(
      "bad_request",
    );
  });
});
