import { afterEach, describe, expect, test } from "bun:test";
import { mkdir, mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import packageJson from "../../package.json";
import { actualizeModels } from "../../src/providers/actualize";
import { createAnthropic } from "../../src/providers/anthropic";
import {
  findModel,
  loadModelsDev,
  providerFromCatalog,
  resetCatalogCache,
} from "../../src/providers/catalog";
import { isOpenCode, requestHeaders } from "../../src/providers/compat";
import { discoverProvider } from "../../src/providers/discovery";
import { createGemini } from "../../src/providers/gemini";
import { createOpenAiChat } from "../../src/providers/openai-chat";
import { createOpenAiResponses } from "../../src/providers/openai-responses";
import { collect, request, servers, stopServers } from "../helpers/provider-adapters";
import { runtime } from "../helpers/runtime";

afterEach(() => {
  stopServers();
  resetCatalogCache();
});

const OPENCODE_MODELS_DEV = {
  opencode: {
    id: "opencode",
    name: "OpenCode",
    env: ["OPENCODE_API_KEY"],
    npm: "@ai-sdk/openai-compatible",
    api: "https://opencode.ai/inference/openai/v1",
    models: {
      "glm-4.7": {
        id: "glm-4.7",
        provider: { api: "https://opencode.ai/inference/openai/v1" },
        tool_call: true,
      },
      "claude-sonnet-4-6": {
        id: "claude-sonnet-4-6",
        provider: {
          npm: "@ai-sdk/anthropic",
          api: "https://opencode.ai/inference/anthropic/v1",
        },
        tool_call: true,
      },
      "gemini-4-argon": {
        id: "gemini-4-argon",
        provider: {
          npm: "@ai-sdk/google",
          api: "https://opencode.ai/inference/google/v1beta",
        },
        tool_call: true,
      },
      "gpt-5.4": {
        id: "gpt-5.4",
        provider: {
          npm: "@ai-sdk/openai",
          api: "https://opencode.ai/inference/openai/v1",
        },
        tool_call: true,
      },
    },
  },
  "opencode-go": {
    id: "opencode-go",
    name: "OpenCode Go",
    env: ["OPENCODE_API_KEY"],
    npm: "@ai-sdk/openai-compatible",
    api: "https://opencode.ai/inference/go/openai/v1",
    models: {
      "glm-5.2": {
        id: "glm-5.2",
        provider: { api: "https://opencode.ai/inference/go/openai/v1" },
        tool_call: true,
      },
      "minimax-m3": {
        id: "minimax-m3",
        provider: {
          npm: "@ai-sdk/anthropic",
          api: "https://opencode.ai/inference/go/anthropic/v1",
        },
        tool_call: true,
        limit: { context: 200_000, output: 16_384 },
      },
      "gemini-4-argon-contributor": {
        id: "gemini-4-argon-contributor",
        provider: {
          npm: "@ai-sdk/google",
          api: "https://opencode.ai/inference/go/google/v1beta",
        },
        tool_call: true,
      },
      "gpt-5.6-luna": {
        id: "gpt-5.6-luna",
        provider: {
          npm: "@ai-sdk/openai",
          api: "https://opencode.ai/inference/go/openai/v1",
        },
        tool_call: true,
      },
    },
  },
};

describe("OpenCode provider headers", () => {
  test("detects OpenCode providers by id or opencode.ai host", () => {
    expect(isOpenCode({ providerId: "opencode", baseUrl: "https://example.com/v1" })).toBe(true);
    expect(isOpenCode({ providerId: "opencode-go", baseUrl: "https://example.com/v1" })).toBe(true);
    expect(
      isOpenCode({ providerId: "custom", baseUrl: "https://opencode.ai/inference/go/openai/v1" }),
    ).toBe(true);
    expect(isOpenCode({ providerId: "custom", baseUrl: "https://api.opencode.ai/v1" })).toBe(true);
    expect(isOpenCode({ providerId: "openai", baseUrl: "https://api.openai.com/v1" })).toBe(false);
    expect(isOpenCode({ providerId: "custom", baseUrl: "https://notopencode.ai/v1" })).toBe(false);
  });

  test("injects x-opencode-session and honest Flecten User-Agent without overriding explicit headers", () => {
    const withSession = requestHeaders(
      {
        headers: {},
        providerId: "opencode-go",
        baseUrl: "https://opencode.ai/inference/go/openai/v1",
      },
      undefined,
      { promptCacheKey: "flecten:conv-123" },
    );
    expect(withSession["x-opencode-session"]).toBe("flecten:conv-123");
    expect(withSession["user-agent"]).toBe(`flecten/${packageJson.version}`);

    const stateless = requestHeaders(
      {
        headers: {},
        providerId: "custom",
        baseUrl: "https://opencode.ai/inference/go/openai/v1",
      },
      undefined,
      {},
    );
    expect(stateless["x-opencode-session"]).toMatch(/^flecten:/);
    expect(stateless["user-agent"]).toBe(`flecten/${packageJson.version}`);

    const overridden = requestHeaders(
      {
        headers: {
          "X-OpenCode-Session": "custom-session",
          "User-Agent": "custom-agent/1.0",
        },
        providerId: "opencode-go",
        baseUrl: "https://opencode.ai/inference/go/openai/v1",
      },
      undefined,
      { promptCacheKey: "flecten:conv-123" },
    );
    expect(overridden["X-OpenCode-Session"]).toBe("custom-session");
    expect(overridden["x-opencode-session"]).toBeUndefined();
    expect(overridden["User-Agent"]).toBe("custom-agent/1.0");
    expect(overridden["user-agent"]).toBeUndefined();

    const nonOpenCode = requestHeaders(
      { headers: {}, providerId: "openai", baseUrl: "https://api.openai.com/v1" },
      undefined,
      { promptCacheKey: "flecten:conv-123" },
    );
    expect(nonOpenCode["x-opencode-session"]).toBeUndefined();
    expect(nonOpenCode["user-agent"]).toBeUndefined();
  });

  test("sends x-opencode-session and User-Agent across all four protocol adapters", async () => {
    const seen: Record<string, { session: string | null; ua: string | null }> = {};
    const server = Bun.serve({
      port: 0,
      async fetch(req) {
        const path = new URL(req.url).pathname;
        seen[path] = {
          session: req.headers.get("x-opencode-session"),
          ua: req.headers.get("user-agent"),
        };
        if (path.endsWith("/chat/completions")) {
          return new Response(
            'data: {"choices":[{"delta":{"content":"ok"},"finish_reason":"stop"}]}\n\ndata: [DONE]\n\n',
            { headers: { "content-type": "text/event-stream" } },
          );
        }
        if (path.endsWith("/responses")) {
          return new Response(
            [
              'event: response.output_text.delta\ndata: {"type":"response.output_text.delta","delta":"ok"}\n\n',
              'event: response.completed\ndata: {"type":"response.completed","response":{"status":"completed","output":[]}}\n\n',
            ].join(""),
            { headers: { "content-type": "text/event-stream" } },
          );
        }
        if (path.endsWith("/messages")) {
          return new Response(
            [
              'event: message_start\ndata: {"type":"message_start","message":{"usage":{"input_tokens":1,"output_tokens":0}}}\n\n',
              'event: content_block_start\ndata: {"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}\n\n',
              'event: content_block_delta\ndata: {"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"ok"}}\n\n',
              'event: content_block_stop\ndata: {"type":"content_block_stop","index":0}\n\n',
              'event: message_delta\ndata: {"type":"message_delta","delta":{"stop_reason":"end_turn"},"usage":{"output_tokens":1}}\n\n',
              'event: message_stop\ndata: {"type":"message_stop"}\n\n',
            ].join(""),
            { headers: { "content-type": "text/event-stream" } },
          );
        }
        return new Response(
          'data: {"candidates":[{"content":{"parts":[{"text":"ok"}]},"finishReason":"STOP"}]}\n\n',
          { headers: { "content-type": "text/event-stream" } },
        );
      },
    });
    servers.push(server);

    const base = `http://127.0.0.1:${server.port}`;
    const chat = createOpenAiChat(runtime(`${base}/openai/v1`, {}, "opencode-go"));
    const responses = createOpenAiResponses(runtime(`${base}/openai/v1`, {}, "opencode-go"));
    const anthropic = createAnthropic(runtime(`${base}/anthropic/v1`, {}, "opencode-go"));
    const gemini = createGemini(runtime(`${base}/google/v1beta`, {}, "opencode-go"));

    const req = { ...request(), model: "demo", promptCacheKey: "flecten:session-42" };
    await collect(chat.stream(req, new AbortController().signal));
    await collect(responses.stream(req, new AbortController().signal));
    await collect(anthropic.stream(req, new AbortController().signal));
    await collect(gemini.stream(req, new AbortController().signal));

    for (const path of [
      "/openai/v1/chat/completions",
      "/openai/v1/responses",
      "/anthropic/v1/messages",
      "/google/v1beta/models/demo:streamGenerateContent",
    ]) {
      expect(seen[path]).toEqual({
        session: "flecten:session-42",
        ua: `flecten/${packageJson.version}`,
      });
    }
  });
});

describe("OpenCode multi-protocol catalog and discovery", () => {
  test("catalog routes cannot send credentials to a different origin", async () => {
    const cwd = await mkdtemp(join(tmpdir(), "flecten-route-"));
    try {
      const data = structuredClone(OPENCODE_MODELS_DEV);
      data["opencode-go"].models["minimax-m3"].provider.api = "https://other.example/v1";
      const catalog = await loadModelsDev(cwd, true, {
        fetch: Object.assign(async () => Response.json(data), { preconnect: fetch.preconnect }),
      });
      expect(catalog["opencode-go"]?.protocolBaseUrls?.["anthropic-messages"]).toBeUndefined();
      expect(catalog["opencode-go"]?.protocolBaseUrls?.gemini).toBeDefined();
    } finally {
      await rm(cwd, { recursive: true, force: true });
    }
  });

  test("maps per-model protocols and protocolBaseUrls from models.dev without leaking across providers", async () => {
    const cwd = await mkdtemp(join(tmpdir(), "flecten-opencode-catalog-"));
    try {
      const catalog = await loadModelsDev(cwd, true, {
        fetch: Object.assign(async () => Response.json(OPENCODE_MODELS_DEV), {
          preconnect: fetch.preconnect,
        }),
      });

      const go = catalog["opencode-go"];
      expect(go).toBeDefined();
      if (!go) return;
      expect(go.protocol).toBe("openai-chat");
      expect(go.baseUrl).toBe("https://opencode.ai/inference/go/openai/v1");
      expect(go.protocolBaseUrls).toEqual({
        "openai-chat": "https://opencode.ai/inference/go/openai/v1",
        "openai-responses": "https://opencode.ai/inference/go/openai/v1",
        "anthropic-messages": "https://opencode.ai/inference/go/anthropic/v1",
        gemini: "https://opencode.ai/inference/go/google/v1beta",
      });
      expect(go.models["glm-5.2"]?.protocol).toBeUndefined();
      expect(go.models["minimax-m3"]?.protocol).toBe("anthropic-messages");
      expect(go.models["gemini-4-argon-contributor"]?.protocol).toBe("gemini");
      expect(go.models["gpt-5.6-luna"]?.protocol).toBe("openai-responses");

      const config = providerFromCatalog(go);
      expect(config.protocolBaseUrls).toEqual(go.protocolBaseUrls);

      // Connected OpenCode Go lookup preserves gateway protocol; unrelated provider lookup strips it.
      expect(
        findModel(catalog, "minimax-m3", "https://opencode.ai/inference/go/openai/v1")?.protocol,
      ).toBe("anthropic-messages");
      const foreign = findModel(catalog, "minimax-m3", "https://other-proxy.example/v1");
      expect(foreign?.context).toBe(200_000);
      expect(foreign?.protocol).toBeUndefined();
    } finally {
      await rm(cwd, { recursive: true, force: true });
    }
  });

  test("discovers sibling OpenCode Go endpoints cleanly and actualizes per-model protocols", async () => {
    const cwd = await mkdtemp(join(tmpdir(), "flecten-opencode-discover-"));
    try {
      const server = Bun.serve({
        port: 0,
        fetch(req) {
          const path = new URL(req.url).pathname;
          if (req.method === "GET" && path === "/inference/go/openai/v1/models") {
            return Response.json({
              object: "list",
              data: [
                { id: "glm-5.2", object: "model" },
                { id: "minimax-m3", object: "model" },
              ],
            });
          }
          if (req.method === "GET" && path === "/inference/go/anthropic/v1/models") {
            return Response.json({
              data: [{ id: "minimax-m3", display_name: "MiniMax M3" }],
            });
          }
          if (req.method === "POST" && path === "/inference/go/openai/v1/chat/completions") {
            return Response.json({ error: "missing messages" }, { status: 400 });
          }
          if (req.method === "POST" && path === "/inference/go/anthropic/v1/messages") {
            return Response.json({ error: "missing messages" }, { status: 400 });
          }
          return new Response("not found", { status: 404 });
        },
      });
      servers.push(server);

      const base = `http://127.0.0.1:${server.port}`;
      const cache = join(cwd, ".flecten", "cache");
      await mkdir(cache, { recursive: true });
      await writeFile(
        join(cache, "models-dev.json"),
        JSON.stringify({
          opencode: {
            ...OPENCODE_MODELS_DEV.opencode,
            api: `${base}/inference/openai/v1`,
          },
          "opencode-go": {
            ...OPENCODE_MODELS_DEV["opencode-go"],
            api: `${base}/inference/go/openai/v1`,
            models: {
              "glm-5.2": {
                id: "glm-5.2",
                provider: { api: `${base}/inference/go/openai/v1` },
              },
              "minimax-m3": {
                id: "minimax-m3",
                provider: {
                  npm: "@ai-sdk/anthropic",
                  api: `${base}/inference/go/anthropic/v1`,
                },
              },
            },
          },
        }),
      );

      const discovered = await discoverProvider(cwd, {
        protocol: "auto",
        baseUrl: `${base}/inference/go/openai/v1`,
      });
      expect(discovered.providerName).toBe("OpenCode Go");
      expect(discovered.models["minimax-m3"]?.protocol).toBe("anthropic-messages");
      expect(discovered.protocolBaseUrls?.["anthropic-messages"]).toBe(
        `${base}/inference/go/anthropic/v1`,
      );

      const updated = actualizeModels({ "minimax-m3": { name: "MiniMax M3" } }, discovered.models);
      expect(updated.models["minimax-m3"]?.protocol).toBe("anthropic-messages");
    } finally {
      await rm(cwd, { recursive: true, force: true });
    }
  });
});
