import { describe, expect, test } from "bun:test";
import { z } from "zod";
import type { ModelConfig, Protocol, ProviderConfig } from "../../src/config/schema";
import { reviewSubagent } from "../../src/core/subagents/builtin";
import { buildAnthropicBody } from "../../src/providers/anthropic-body";
import { claudeStrictSchema } from "../../src/providers/claude-strict-schema";
import { createGemini } from "../../src/providers/gemini";
import { createOpenAiChat } from "../../src/providers/openai-chat";
import { createOpenAiResponses } from "../../src/providers/openai-responses";
import type { ModelRequest, ProviderRuntime } from "../../src/providers/types";
import { request } from "../helpers/provider-hardening";
import { runtime } from "../helpers/runtime";

/** The body one adapter sends to `baseUrl`, captured without any network access. */
async function sent(
  protocol: Protocol,
  baseUrl: string,
  model: string,
  overrides: { request?: Partial<ModelRequest>; model?: ModelConfig; provider?: object } = {},
): Promise<Record<string, unknown>> {
  let body: Record<string, unknown> = {};
  const config = { protocol, models: { [model]: overrides.model ?? {} }, ...overrides.provider };
  const target: ProviderRuntime = {
    ...runtime(baseUrl, config as Partial<ProviderConfig>),
    fetch: async (_url, init) => {
      body = JSON.parse(String(init?.body)) as Record<string, unknown>;
      return new Response("stop", { status: 400 });
    },
  };
  const input: ModelRequest = {
    ...request(),
    model,
    toolChoice: "required",
    ...overrides.request,
  };
  if (protocol === "anthropic-messages") return buildAnthropicBody(input, target);
  const create = {
    "openai-chat": createOpenAiChat,
    "openai-responses": createOpenAiResponses,
    gemini: createGemini,
  }[protocol];
  const events = create(target).stream(input, new AbortController().signal);
  await expect(
    (async () => {
      for await (const _event of events);
    })(),
  ).rejects.toThrow("400");
  return body;
}

describe("documented forced tool limits", () => {
  const off = { request: { reasoning: "none" as const } };
  const cases: Array<[string, Protocol, string, string, Parameters<typeof sent>[3], unknown]> = [
    [
      "DeepSeek thinks by default",
      "openai-chat",
      "https://api.deepseek.com",
      "deepseek-flash",
      {},
      "auto",
    ],
    [
      "DeepSeek without thinking",
      "openai-chat",
      "https://api.deepseek.com",
      "deepseek-flash",
      off,
      "required",
    ],
    ["Z.AI", "openai-chat", "https://api.z.ai/api/paas/v4", "glm-5.3", off, "auto"],
    [
      "MiniMax Responses",
      "openai-responses",
      "https://api.minimax.io/v1",
      "MiniMax-M4",
      {},
      "auto",
    ],
    [
      "Qwen workspace host",
      "openai-chat",
      "https://w1.ap-southeast-1.maas.aliyuncs.com/compatible-mode/v1",
      "qwen4-max",
      {},
      "auto",
    ],
    [
      "Qwen without thinking",
      "openai-chat",
      "https://dashscope-intl.aliyuncs.com/compatible-mode/v1",
      "qwen4-max",
      off,
      "required",
    ],
    ["Kimi K2.6", "openai-chat", "https://api.moonshot.ai/v1", "kimi-k2.6", off, "auto"],
    ["Kimi K3", "openai-chat", "https://api.moonshot.ai/v1", "kimi-k3", {}, "required"],
    [
      "the same model on another host",
      "openai-chat",
      "https://relay.example/v1",
      "kimi-k2.6",
      {},
      "required",
    ],
    [
      "a host that only contains the name",
      "openai-chat",
      "https://api.z.ai.example/v1",
      "glm-5.3",
      {},
      "required",
    ],
    [
      "Claude through a gateway",
      "openai-chat",
      "https://openrouter.ai/api/v1",
      "anthropic/claude-opus-5.5",
      {},
      "auto",
    ],
    ["OpenAI", "openai-responses", "https://api.openai.com/v1", "gpt-5.1", {}, "required"],
  ];
  for (const [name, protocol, baseUrl, model, overrides, expected] of cases)
    test(`${name}: ${expected}`, async () => {
      expect((await sent(protocol, baseUrl, model, overrides)).tool_choice).toBe(expected);
    });

  test("settings override the documented limit in both directions", async () => {
    const forced = await sent("openai-chat", "https://api.z.ai/api/paas/v4", "glm-5.3", {
      model: { compat: { forcedToolChoice: "always" } },
    });
    expect(forced.tool_choice).toBe("required");
    const gemini = await sent("gemini", "https://relay.example/v1beta", "gemini-3", {
      provider: { forcedToolChoice: "never" },
    });
    expect(gemini.toolConfig).toEqual({ functionCallingConfig: { mode: "AUTO" } });
    const native = await sent("gemini", "https://relay.example/v1beta", "gemini-3");
    expect(native.toolConfig).toEqual({ functionCallingConfig: { mode: "ANY" } });
  });
});

describe("Claude Messages requests", () => {
  const claude = "https://api.anthropic.com";

  test("a renamed model resolves through its API id or catalog id", async () => {
    for (const model of [
      { apiId: "claude-opus-5-5" },
      { canonicalId: "anthropic/claude-opus-5-5" },
    ]) {
      const body = await sent("anthropic-messages", claude, "main", {
        model,
        ...(model.apiId ? { request: { apiModel: model.apiId } } : {}),
      });
      expect(body.tool_choice).toEqual({ type: "auto" });
    }
  });

  test("a new Claude release follows its family without a list entry", async () => {
    const off = { request: { reasoning: "none" as const } };
    for (const id of [
      "claude-opus-5-5",
      "claude-opus-5-7",
      "claude-opus-6",
      "anthropic/claude-sonnet-5.7",
      "claude-6.1-sonnet",
      "claude-fable-5-1",
      "claude-mythos-6",
    ]) {
      const body = await sent("anthropic-messages", claude, id, off);
      expect([id, body.tool_choice]).toEqual([id, { type: "auto" }]);
      expect([id, body.thinking]).toEqual([id, undefined]);
    }
    for (const id of [
      "claude-opus-5",
      "claude-opus-4-8",
      "claude-sonnet-4-20250514",
      "claude-fable-5",
      "claude-haiku-5-5",
      "claude-opus-6-distill",
      "octopus-6",
    ]) {
      const body = await sent("anthropic-messages", claude, id);
      expect([id, body.tool_choice]).toEqual([id, { type: "any" }]);
    }
  });

  test("thinking turns off the way each model accepts", async () => {
    const off = { request: { reasoning: "none" as const } };
    for (const id of ["claude-opus-5-5", "claude-opus-5-6", "claude-sonnet-5-6"]) {
      const body = await sent("anthropic-messages", claude, id, off);
      expect(body.thinking).toBeUndefined();
      expect(body.output_config).toEqual({ effort: "low" });
    }
    const sonnet = await sent("anthropic-messages", claude, "claude-sonnet-5-5", off);
    expect(sonnet.thinking).toEqual({ type: "between_tools" });
    const older = await sent("anthropic-messages", claude, "claude-opus-5", off);
    expect(older.thinking).toEqual({ type: "disabled" });
  });

  test("a manual thinking budget cannot be combined with a forced call", async () => {
    const budget = { reasoning: "high" as const, maxTokens: 8192 };
    const thinking = await sent("anthropic-messages", claude, "claude-sonnet-4-5", {
      request: budget,
    });
    expect(thinking.thinking).toMatchObject({ type: "enabled" });
    expect(thinking.tool_choice).toEqual({ type: "auto" });
    const plain = await sent("anthropic-messages", claude, "claude-sonnet-4-5");
    expect(plain.tool_choice).toEqual({ type: "any" });
  });
});

const FINDING = {
  required: ["severity", "message"],
  additionalProperties: false,
  properties: {
    message: { type: "string", description: "Constraints: minLength 1." },
    file: { type: "string" },
    line: { type: "integer", description: "Constraints: exclusiveMinimum 0." },
  },
};

describe("strict schema for Claude", () => {
  test("keeps optional fields optional and describes unsupported constraints", () => {
    const schema = claudeStrictSchema(z.toJSONSchema(reviewSubagent.resultSchema));
    expect(schema).toBeDefined();
    expect(schema?.properties).toMatchObject({ findings: { items: FINDING } });
    expect(JSON.stringify(schema)).not.toContain('"minLength"');
  });

  test("stays non-strict when the shape is outside the supported subset", async () => {
    const open = {
      type: "object",
      properties: { map: { type: "object", additionalProperties: {} } },
    };
    expect(claudeStrictSchema(open)).toBeUndefined();
    const body = await sent("anthropic-messages", "https://api.anthropic.com", "claude-opus-5-5", {
      request: { tools: [{ name: "map", description: "Map", parameters: open }] },
    });
    expect((body.tools as object[])[0]).not.toHaveProperty("strict");
    expect(body.tool_choice).toEqual({ type: "auto" });
  });
});
