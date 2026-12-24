import { afterEach, describe, expect, test } from "bun:test";
import {
  isHttpServerConfig,
  McpHttpServerConfigSchema,
  McpServerConfigSchema,
  McpStdioServerConfigSchema,
  parseMcpServerConfig,
} from "../../src/mcp/config";
import { McpHealth } from "../../src/mcp/health";
import { InMemoryTokenProvider } from "../../src/mcp/oauth";
import { connectMcpServers } from "../../src/mcp/session";
import type { ToolContext } from "../../src/tools/types";
import { ReadTracker } from "../../src/tools/util/read-tracker";
import { mcpHttpServer, mcpReply } from "../fixtures/mcp-http-server";

const servers: Array<ReturnType<typeof Bun.serve>> = [];
afterEach(() => {
  for (const server of servers.splice(0)) server.stop(true);
});

const tool = { name: "echo", inputSchema: { type: "object", properties: {} } };
const context = () =>
  ({
    sessionId: "s_http",
    cwd: ".",
    signal: new AbortController().signal,
    logDir: ".",
    limits: {
      maxOutputBytes: 1000,
      maxOutputLines: 10,
      bashTimeoutMs: 1000,
      readLimitLines: 10,
    },
    reads: new ReadTracker(),
  }) as ToolContext;

describe("MCP Streamable HTTP", () => {
  test("initializes, sends custom headers and echoes session and protocol version", async () => {
    const seen: Headers[] = [];
    const server = mcpHttpServer((message, request) => {
      seen.push(request.headers);
      if (message.method === "initialize")
        return mcpReply(
          message.id,
          {
            protocolVersion: "2025-06-18",
            capabilities: { tools: {} },
            serverInfo: { name: "fake", version: "1.0.0" },
            instructions: "Use echo.",
          },
          { "mcp-session-id": "session-1" },
        );
      if (message.method === "tools/list") return { tools: [tool] };
      return undefined;
    });
    servers.push(server);
    const runtime = await connectMcpServers(
      { remote: parseMcpServerConfig({ url: server.url.href, headers: { "x-team": "blue" } }) },
      ".",
    );
    try {
      expect(runtime.statuses[0]).toMatchObject({ state: "ready", protocol: "2025-06-18" });
      expect(runtime.instructions[0]?.text).toContain("Use echo.");
      const headers = seen.at(-1);
      expect(headers?.get("mcp-session-id")).toBe("session-1");
      expect(headers?.get("mcp-protocol-version")).toBe("2025-06-18");
      expect(headers?.get("x-team")).toBe("blue");
    } finally {
      await runtime.close();
    }
  });

  test("refreshes a token once after a 401 response", async () => {
    const tokens: Array<string | null> = [];
    const server = mcpHttpServer((message, request) => {
      if (message.method !== "tools/list") return undefined;
      tokens.push(request.headers.get("authorization"));
      if (tokens.length === 1) return new Response("unauthorized", { status: 401 });
      return { tools: [] };
    });
    servers.push(server);
    const provider = new InMemoryTokenProvider({ token: "old", refresh: () => "new" });
    const runtime = await connectMcpServers(
      { remote: parseMcpServerConfig({ url: server.url.href }) },
      ".",
      { tokenProvider: provider },
    );
    try {
      expect(runtime.statuses[0]?.state).toBe("ready");
      expect(tokens).toEqual(["Bearer old", "Bearer new"]);
      expect(provider.refreshCount).toBe(1);
    } finally {
      await runtime.close();
    }
  });

  test("ends a silent tool call after the server timeout", async () => {
    const server = mcpHttpServer(async (message) => {
      if (message.method === "tools/list") return { tools: [tool] };
      if (message.method === "tools/call") await Bun.sleep(1500);
      return undefined;
    });
    servers.push(server);
    const runtime = await connectMcpServers(
      { remote: parseMcpServerConfig({ url: server.url.href, timeoutMs: 1000 }) },
      ".",
    );
    try {
      const result = await runtime.tools[0]?.execute({}, context());
      expect(result?.ok).toBe(false);
      expect(result?.error).toContain("timed out");
    } finally {
      await runtime.close();
    }
  });

  test("reconnects with backoff through a degraded state", async () => {
    let attempts = 0;
    const states: string[] = [];
    const health = new McpHealth({
      connect: async () => {
        attempts += 1;
        if (attempts === 1) throw new Error("warming up");
      },
      baseDelayMs: 5,
      maxDelayMs: 20,
      maxAttempts: 3,
      onChange: (snapshot) => states.push(snapshot.state),
    });
    health.start();
    while (health.state !== "ready") await Bun.sleep(5);
    expect(states).toEqual(["connecting", "degraded", "connecting", "ready"]);
    expect(health.snapshot().counters).toEqual({
      attempts: 2,
      successes: 1,
      failures: 1,
      reconnects: 1,
    });
    health.close();
    expect(health.snapshot()).toMatchObject({ state: "closed" });
  });
});

describe("MCP config", () => {
  test("validates HTTP and stdio server shapes", () => {
    const http = McpHttpServerConfigSchema.parse({
      url: "https://example.com/mcp",
      oauth: { scopes: ["read"] },
    });
    expect(http).toMatchObject({ headers: {}, enabled: true, oauth: { scopes: ["read"] } });

    const stdio = McpStdioServerConfigSchema.parse({ command: "bun", args: ["server.ts"] });
    expect(stdio).toMatchObject({ args: ["server.ts"], env: {}, protocol: "auto" });

    const parsed = parseMcpServerConfig({ url: "http://127.0.0.1:3000/mcp" });
    expect(isHttpServerConfig(parsed)).toBe(true);
    expect(() => McpServerConfigSchema.parse({ url: "file:///tmp/socket" })).toThrow();
    expect(() =>
      McpServerConfigSchema.parse({ url: "http://127.0.0.1/mcp", command: "bun" }),
    ).toThrow();
    expect(() => McpServerConfigSchema.parse({})).toThrow();
  });
});
