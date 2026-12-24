import { afterEach, describe, expect, test } from "bun:test";
import { mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { McpHttpServerConfig } from "../../src/mcp/config";
import { mcpMedia } from "../../src/mcp/media";
import type { McpSecureStore } from "../../src/mcp/oauth";
import { McpOAuthClient } from "../../src/mcp/oauth-client";
import { connectMcpServers } from "../../src/mcp/session";
import { createMcpTool } from "../../src/mcp/tools";
import type { ToolContext } from "../../src/tools/types";
import { ReadTracker } from "../../src/tools/util/read-tracker";
import { mcpHttpServer, mcpReply, mcpStream } from "../fixtures/mcp-http-server";

const dirs: string[] = [];
const servers: Array<ReturnType<typeof Bun.serve>> = [];
const limits = {
  maxOutputBytes: 50_000,
  maxOutputLines: 2000,
  bashTimeoutMs: 10_000,
  readLimitLines: 2000,
};

async function tempDir(): Promise<string> {
  const dir = await mkdtemp(join(tmpdir(), "flecten-mcp-resilience-"));
  dirs.push(dir);
  return dir;
}

function startServer(
  fetch: (request: Request) => Response | Promise<Response>,
): ReturnType<typeof Bun.serve> {
  const server = Bun.serve({ port: 0, fetch });
  servers.push(server);
  return server;
}

function toolContext(cwd: string): ToolContext {
  return {
    sessionId: "s_resilience",
    cwd,
    signal: new AbortController().signal,
    logDir: join(cwd, ".flecten/logs"),
    limits,
    reads: new ReadTracker(),
  };
}

async function waitFor(check: () => boolean, timeoutMs = 3000): Promise<void> {
  const deadline = Date.now() + timeoutMs;
  while (!check()) {
    if (Date.now() >= deadline) throw new Error("condition timed out");
    await Bun.sleep(10);
  }
}

afterEach(async () => {
  for (const server of servers.splice(0)) server.stop(true);
  await Promise.all(dirs.splice(0).map((dir) => rm(dir, { recursive: true, force: true })));
});

describe("MCP resilience and protocol fixes (D1, D3, D4, D11)", () => {
  test("D1: stdio crash marks server degraded and auto-reconnects on next call", async () => {
    const cwd = await tempDir();
    const script = join(cwd, "crashy-mcp.ts");
    await writeFile(
      script,
      `
import { createInterface } from "node:readline";
const rl = createInterface({ input: process.stdin });
rl.on("line", (line) => {
  const msg = JSON.parse(line);
  if (msg.method === "initialize") {
    process.stdout.write(JSON.stringify({
      jsonrpc: "2.0",
      id: msg.id,
      result: {
        protocolVersion: "2024-11-05",
        capabilities: { tools: {} },
        serverInfo: { name: "crashy", version: "1.0.0" },
      },
    }) + "\\n");
    return;
  }
  if (msg.method === "tools/list") {
    process.stdout.write(JSON.stringify({
      jsonrpc: "2.0",
      id: msg.id,
      result: {
        tools: [{
          name: "ping",
          description: "Ping or crash",
          inputSchema: { type: "object", properties: { crash: { type: "boolean" } } },
        }],
      },
    }) + "\\n");
    return;
  }
  if (msg.method === "tools/call") {
    const crash = Boolean(msg.params?.arguments?.crash);
    process.stdout.write(JSON.stringify({
      jsonrpc: "2.0",
      id: msg.id,
      result: { content: [{ type: "text", text: "pid:" + process.pid }] },
    }) + "\\n");
    if (crash) setTimeout(() => process.exit(1), 10);
  }
});
`,
    );

    const runtime = await connectMcpServers(
      {
        crashy: {
          command: process.execPath,
          args: [script],
          enabled: true,
          protocol: "legacy",
          timeoutMs: 5000,
        },
      },
      cwd,
      { health: { baseDelayMs: 5_000, maxDelayMs: 10_000, maxAttempts: 3 } },
    );

    try {
      expect(runtime.statuses[0]?.state).toBe("ready");
      const ping = runtime.tools.find((tool) => tool.name === "mcp_crashy_ping");
      expect(ping).toBeDefined();

      const first = await ping?.execute({ crash: true }, toolContext(cwd));
      expect(first?.ok).toBe(true);
      const firstPid = first?.output;

      await waitFor(() => runtime.statuses[0]?.state === "degraded");
      expect(runtime.health("crashy")[0]?.state).toBe("degraded");

      // Next call auto-reconnects to a fresh child process without waiting for backoff timer.
      const second = await ping?.execute({ crash: false }, toolContext(cwd));
      expect(second?.ok).toBe(true);
      expect(second?.output).not.toBe(firstPid);
      expect(runtime.statuses[0]?.state).toBe("ready");
    } finally {
      await runtime.close();
    }
  });

  test("D1: HTTP 404 stale session marks health degraded and re-handshakes", async () => {
    const cwd = await tempDir();
    let generation = 0;
    let expireNextCall = true;
    const server = mcpHttpServer((msg, request) => {
      if (msg.method === "initialize") {
        generation += 1;
        return mcpReply(
          msg.id,
          {
            protocolVersion: "2025-06-18",
            capabilities: { tools: {} },
            serverInfo: { name: "http-rebind", version: "1.0.0" },
          },
          { "mcp-session-id": `sess-${generation}` },
        );
      }
      if (msg.method === "tools/list")
        return { tools: [{ name: "echo", inputSchema: { type: "object", properties: {} } }] };
      if (msg.method === "tools/call") {
        if (expireNextCall) {
          expireNextCall = false;
          return new Response("session expired", { status: 404 });
        }
        return {
          content: [{ type: "text", text: `session:${request.headers.get("mcp-session-id")}` }],
        };
      }
      return undefined;
    });
    servers.push(server);

    const runtime = await connectMcpServers(
      { remote: { url: server.url.toString(), enabled: true, timeoutMs: 5000 } },
      cwd,
      { health: { baseDelayMs: 5_000, maxDelayMs: 10_000, maxAttempts: 3 } },
    );

    try {
      expect(runtime.statuses[0]?.state).toBe("ready");
      const echo = runtime.tools.find((tool) => tool.name === "mcp_remote_echo");
      const failed = await echo?.execute({}, toolContext(cwd));
      expect(failed?.ok).toBe(false);
      expect(runtime.statuses[0]?.state).toBe("degraded");
      expect(runtime.health("remote")[0]?.counters?.failures).toBeGreaterThanOrEqual(1);

      // Next call re-handshakes cleanly with a fresh session ID.
      const recovered = await echo?.execute({}, toolContext(cwd));
      expect(recovered?.ok).toBe(true);
      expect(recovered?.output).toBe("session:sess-2");
      expect(runtime.statuses[0]?.state).toBe("ready");
    } finally {
      await runtime.close();
    }
  });

  test("D3: HTTP progress notifications reset the request timeout", async () => {
    const cwd = await tempDir();
    const server = mcpHttpServer((msg) => {
      if (msg.method === "tools/list")
        return { tools: [{ name: "slow", inputSchema: { type: "object", properties: {} } }] };
      if (msg.method !== "tools/call") return undefined;
      const meta = msg.params?._meta as { progressToken?: string | number };
      return mcpStream(async (send) => {
        for (let step = 1; step <= 4; step += 1) {
          await Bun.sleep(400);
          send({
            jsonrpc: "2.0",
            method: "notifications/progress",
            params: { progressToken: meta.progressToken, progress: step, total: 4 },
          });
        }
        send({
          jsonrpc: "2.0",
          id: msg.id,
          result: { content: [{ type: "text", text: "finished after progress" }] },
        });
      });
    });
    servers.push(server);

    const runtime = await connectMcpServers(
      { remote: { url: server.url.toString(), enabled: true, timeoutMs: 1000 } },
      cwd,
    );
    try {
      // About 1.6s in total, longer than the 1s timeout that each progress note restarts.
      const result = await runtime.tools[0]?.execute({}, toolContext(cwd));
      expect(result?.output).toBe("finished after progress");
    } finally {
      await runtime.close();
    }
  });

  test("D4: OAuth callback closes loopback server on decline and merges same-origin custom headers", async () => {
    const seenHeaders: Array<{ path: string; cfId: string | null; auth: string | null }> = [];
    const authServer = startServer((request) => {
      const url = new URL(request.url);
      seenHeaders.push({
        path: url.pathname,
        cfId: request.headers.get("cf-access-client-id"),
        auth: request.headers.get("authorization"),
      });
      if (url.pathname === "/.well-known/oauth-protected-resource") {
        return Response.json({
          resource: `${url.origin}/mcp`,
          authorization_servers: [url.origin],
        });
      }
      if (url.pathname === "/.well-known/oauth-authorization-server") {
        return Response.json({
          issuer: url.origin,
          authorization_endpoint: `${url.origin}/authorize`,
          token_endpoint: `${url.origin}/token`,
          response_types_supported: ["code"],
          code_challenge_methods_supported: ["S256"],
        });
      }
      return new Response("not found", { status: 404 });
    });

    const storeMap = new Map<string, string>();
    const store: McpSecureStore = {
      get: (k) => storeMap.get(k),
      set: (k, v) => void storeMap.set(k, v),
      setMany: (entries) => {
        for (const [k, v] of Object.entries(entries)) storeMap.set(k, v);
      },
      delete: (k) => void storeMap.delete(k),
    };
    const config: McpHttpServerConfig = {
      url: `${authServer.url.origin}/mcp`,
      headers: { "CF-Access-Client-Id": "gateway-id-123" },
      oauth: { scopes: ["read"], clientId: "client-1" },
      enabled: true,
      timeoutMs: 5000,
    };

    const oauth = new McpOAuthClient("gw", config, store, async () => undefined);
    try {
      const pending = await oauth.start();
      expect(pending.state).toBe("pending");
      expect(oauth.redirectUrl).toBeDefined();
      expect(seenHeaders.some((entry) => entry.cfId === "gateway-id-123")).toBe(true);

      // User declines authorization in browser callback.
      const callbackUrl = new URL(oauth.redirectUrl ?? "");
      callbackUrl.searchParams.set("state", oauth.state());
      callbackUrl.searchParams.set("error", "access_denied");
      const declineRes = await fetch(callbackUrl);
      expect(declineRes.status).toBe(400);
      expect(oauth.status()).toMatchObject({
        server: "gw",
        state: "error",
        error: "access_denied",
      });

      // Loopback server closes shortly after flushing response (no port/server leak).
      await Bun.sleep(100);
      await expect(fetch(callbackUrl)).rejects.toThrow();
    } finally {
      oauth.cancel();
    }
  });

  test("D11: mcpMedia strips base64 whitespace and degrades unsupported MIME types safely", async () => {
    const cwd = await tempDir();
    const pngBase64 = Buffer.from([0x89, 0x50, 0x4e, 0x47]).toString("base64");
    const wrapped = `${pngBase64.slice(0, 4)}\n  ${pngBase64.slice(4)}\r\n`;

    const parts = mcpMedia([{ type: "image", mimeType: "image/png", data: wrapped }]);
    expect(parts).toHaveLength(1);
    expect(parts[0]?.data).toBe(pngBase64);

    // Valid non-allowlisted MIME types do not throw; tool call succeeds with text placeholder.
    const svgBase64 = Buffer.from("<svg/>").toString("base64");
    expect(mcpMedia([{ type: "image", mimeType: "image/svg+xml", data: svgBase64 }])).toEqual([]);
    expect(mcpMedia([{ type: "audio", mimeType: "audio/mp3", data: svgBase64 }])).toEqual([]);

    const tool = createMcpTool(
      "icons",
      {
        command: "echo",
        args: [],
        env: {},
        enabled: true,
        protocol: "auto",
        timeoutMs: 5000,
      },
      {
        callTool: async () => ({
          content: [{ type: "image", mimeType: "image/svg+xml", data: svgBase64 }],
        }),
      },
      { name: "icon", inputSchema: { type: "object", properties: {} } },
      "mcp_icons_icon",
    );
    const result = await tool?.execute({}, toolContext(cwd));
    expect(result?.ok).toBe(true);
    expect(result?.output).toContain("[image image/svg+xml,");
  });
});
