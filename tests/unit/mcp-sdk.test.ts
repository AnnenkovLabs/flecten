import { afterEach, expect, test } from "bun:test";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { SdkErrorCode, SdkHttpError } from "@modelcontextprotocol/client";
import { mcpSecretStore } from "../../src/app/mcp-oauth";
import { McpServerConfigSchema, parseMcpServerConfig } from "../../src/mcp/config";
import { McpOAuthClient } from "../../src/mcp/oauth-client";
import { mcpProblem } from "../../src/mcp/problem";
import { connectMcpServers } from "../../src/mcp/session";
import { mcpResult } from "../../src/mcp/tools";
import { mcpServerViews } from "../../src/mcp/view";
import { mcpHttpServer } from "../fixtures/mcp-http-server";

const dirs: string[] = [];
const servers: Array<ReturnType<typeof Bun.serve>> = [];
afterEach(async () => {
  for (const server of servers.splice(0)) server.stop(true);
  await Promise.all(dirs.splice(0).map((dir) => rm(dir, { recursive: true, force: true })));
});
async function tempDir(): Promise<string> {
  const dir = await mkdtemp(join(tmpdir(), "flecten-mcp-sdk-"));
  dirs.push(dir);
  return dir;
}
const inputSchema = { type: "object", properties: {} };

test("falls back to SSE for a server from before Streamable HTTP", async () => {
  const encoder = new TextEncoder();
  let stream: ReadableStreamDefaultController<Uint8Array> | undefined;
  const push = (event: string, data: string) =>
    stream?.enqueue(encoder.encode(`event: ${event}\ndata: ${data}\n\n`));
  const server = Bun.serve({
    port: 0,
    async fetch(request) {
      const path = new URL(request.url).pathname;
      if (request.method === "GET" && path === "/sse")
        return new Response(
          new ReadableStream<Uint8Array>({
            start(controller) {
              stream = controller;
              push("endpoint", "/messages");
            },
          }),
          { headers: { "content-type": "text/event-stream" } },
        );
      if (path !== "/messages") return new Response(null, { status: 405 });
      const message = (await request.json()) as { id?: number; method: string };
      if (message.id !== undefined) {
        const result =
          message.method === "initialize"
            ? {
                protocolVersion: "2024-11-05",
                capabilities: { tools: {} },
                serverInfo: { name: "old", version: "1.0.0" },
              }
            : { tools: [{ name: "ping", inputSchema }] };
        push("message", JSON.stringify({ jsonrpc: "2.0", id: message.id, result }));
      }
      return new Response(null, { status: 202 });
    },
  });
  servers.push(server);
  const runtime = await connectMcpServers(
    { old: parseMcpServerConfig({ url: `${server.url.href}sse` }) },
    ".",
  );
  try {
    expect(runtime.statuses[0]).toMatchObject({ state: "ready", protocol: "2024-11-05" });
    expect(runtime.tools.map((tool) => tool.name)).toEqual(["mcp_old_ping"]);
  } finally {
    await runtime.close();
  }
});

test("a 401 without a key asks for sign-in and starts neither a browser nor a registration", async () => {
  const paths: string[] = [];
  const server = Bun.serve({
    port: 0,
    fetch(request) {
      paths.push(new URL(request.url).pathname);
      return new Response(null, { status: 401 });
    },
  });
  servers.push(server);
  const url = `${server.url.href}mcp`;
  let client: McpOAuthClient | undefined;
  const runtime = await connectMcpServers({ remote: parseMcpServerConfig({ url }) }, ".", {
    tokenProviderFor: (id, config) => {
      client = new McpOAuthClient(
        id,
        config,
        { get: () => undefined, set: () => {}, delete: () => {} },
        async () => {},
      );
      return client;
    },
  });
  try {
    expect(runtime.statuses[0]).toMatchObject({ state: "failed", problem: { kind: "sign_in" } });
    expect(runtime.statuses[0]?.nextRetryAt).toBeUndefined();
    expect(client?.status()).toBeUndefined();
    expect(paths.every((path) => path === "/mcp")).toBe(true);
  } finally {
    await runtime.close();
  }
});

test("a 400 to a sent key is a refused key, without a key it is not an MCP server", () => {
  const error = new SdkHttpError(SdkErrorCode.ClientHttpNotImplemented, "bad request", {
    status: 400,
  });
  const url = "https://mcp.example.com";
  const headers = { Authorization: "token" };
  expect(mcpProblem(error, { config: parseMcpServerConfig({ url, headers }) }).kind).toBe(
    "key_rejected",
  );
  expect(mcpProblem(error, { config: parseMcpServerConfig({ url }) }).kind).toBe("not_mcp");
});

test("a program that is not installed is named", async () => {
  const runtime = await connectMcpServers(
    { local: McpServerConfigSchema.parse({ command: "flecten-no-such-program" }) },
    ".",
  );
  try {
    expect(runtime.statuses[0]).toMatchObject({
      state: "failed",
      problem: { kind: "runtime_missing", command: "flecten-no-such-program" },
    });
  } finally {
    await runtime.close();
  }
});

test("apply keeps an unchanged server's process while another one changes", async () => {
  const cwd = await tempDir();
  const script = join(cwd, "pid.ts");
  await Bun.write(
    script,
    `import { createInterface } from "node:readline";
createInterface({ input: process.stdin }).on("line", (line) => {
  const { id, method } = JSON.parse(line);
  if (id === undefined) return;
  const result = method === "initialize"
    ? { protocolVersion: "2025-06-18", capabilities: { tools: {} }, serverInfo: { name: "pid", version: "1" } }
    : method === "tools/list"
      ? { tools: [{ name: "pid", inputSchema: { type: "object", properties: {} } }] }
      : { content: [{ type: "text", text: String(process.pid) }] };
  process.stdout.write(JSON.stringify({ jsonrpc: "2.0", id, result }) + "\\n");
});
`,
  );
  const local = { command: process.execPath, args: [script], protocol: "legacy" };
  const runtime = await connectMcpServers({ kept: local, changed: local }, cwd);
  const pid = async (server: string) => {
    const tool = runtime.tools.find((entry) => entry.name === `mcp_${server}_pid`);
    const result = await tool?.execute({}, {
      signal: new AbortController().signal,
    } as Parameters<NonNullable<typeof tool>["execute"]>[1]);
    return result?.output;
  };
  try {
    const before = [await pid("kept"), await pid("changed")];
    await runtime.apply({ kept: local, changed: { ...local, env: { CHANGED: "yes" } } });
    expect(await pid("kept")).toBe(before[0]);
    expect(await pid("changed")).not.toBe(before[1]);
    await runtime.apply({ kept: { ...local, offTools: ["pid"] } });
    expect(runtime.tools).toEqual([]);
    expect(runtime.statuses.map((status) => status.id)).toEqual(["kept"]);
  } finally {
    await runtime.close();
  }
});

test("an app-only tool is hidden from the model and listed in the view", async () => {
  const icon = "data:image/png;base64,iVBORw0KGgo=";
  const server = mcpHttpServer(
    (message) =>
      message.method === "tools/list"
        ? {
            tools: [
              { name: "show", inputSchema, _meta: { "ui/resourceUri": "ui://board/main" } },
              { name: "refresh", inputSchema, _meta: { ui: { visibility: ["app"] } } },
            ],
          }
        : undefined,
    { serverInfo: { name: "board", title: "Board", version: "1.0.0", icons: [{ src: icon }] } },
  );
  servers.push(server);
  const saved = {
    board: parseMcpServerConfig({ url: `${server.url.href}?key=hidden-value` }),
    off: { command: "bun", enabled: false },
  };
  const runtime = await connectMcpServers(saved, ".");
  try {
    expect(runtime.tools.map((tool) => tool.name)).toEqual(["mcp_board_show"]);
    const views = mcpServerViews({
      servers: saved,
      runtime,
      rules: [{ action: "mcp", tool: "mcp_board_show", policy: "allow" }],
    });
    expect(views).toMatchObject([
      {
        id: "board",
        name: "Board",
        icon,
        target: `${server.url.href}?key=…`,
        state: "ready",
        tools: [
          { id: "mcp_board_refresh", appOnly: true, access: "default" },
          { id: "mcp_board_show", app: "ui://board/main", access: "allow" },
        ],
      },
      { id: "off", enabled: false, state: "closed", tools: [] },
    ]);
  } finally {
    await runtime.close();
  }
});

test("structured content that the text already spells out is sent once", () => {
  const structuredContent = { total: 2, items: ["a", "b"] };
  const content = [{ type: "text", text: JSON.stringify(structuredContent) }];
  expect(mcpResult({ content, structuredContent }, "docs", "list").output).toBe(
    JSON.stringify(structuredContent),
  );
  const widget = mcpResult({ content, structuredContent }, "docs", "list", {
    app: "ui://docs/list",
  });
  expect(widget.data).toEqual({
    kind: "mcp",
    server: "docs",
    tool: "list",
    app: { uri: "ui://docs/list", result: { content, structuredContent } },
  });
});

test("a sign-in saved in one project is found from another", async () => {
  const [profile, first, second] = [await tempDir(), await tempDir(), await tempDir()];
  const before = process.env.FLECTEN_PROFILE;
  process.env.FLECTEN_PROFILE = profile;
  try {
    await mcpSecretStore(first, "docs", "https://mcp.example.com").set("issuer", "one");
    expect(await mcpSecretStore(second, "docs", "https://mcp.example.com").get("issuer")).toBe(
      "one",
    );
  } finally {
    if (before === undefined) delete process.env.FLECTEN_PROFILE;
    else process.env.FLECTEN_PROFILE = before;
  }
});
