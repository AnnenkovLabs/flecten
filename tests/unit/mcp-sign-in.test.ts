import { afterEach, expect, test } from "bun:test";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { extensionRuntime } from "../../src/app/extension-runtime";
import { McpAppContexts } from "../../src/app/mcp-app-context";
import { mcpSecretStore } from "../../src/app/mcp-oauth";
import { defaultConfig } from "../../src/config/defaults";
import { prepareSessionInput } from "../../src/core/session/run-input";
import { McpHttpServerConfigSchema, parseMcpServerConfig } from "../../src/mcp/config";
import { MCP_REDIRECT, McpOAuthClient } from "../../src/mcp/oauth-client";
import { connectMcpServers } from "../../src/mcp/session";
import { mcpHttpServer, mcpReply } from "../fixtures/mcp-http-server";

const dirs: string[] = [];
const servers: Array<ReturnType<typeof Bun.serve>> = [];
afterEach(async () => {
  for (const server of servers.splice(0)) server.stop(true);
  await Promise.all(dirs.splice(0).map((dir) => rm(dir, { recursive: true, force: true })));
});

const toolContext = { signal: new AbortController().signal } as never;

function memoryStore(values = new Map<string, string>()) {
  return {
    get: (key: string) => values.get(key),
    set: (key: string, value: string) => void values.set(key, value),
    delete: (key: string) => void values.delete(key),
  };
}

/** A sign-in service with an MCP server that wants `Bearer new`. */
function signInService(options: { refreshWorks?: boolean } = {}) {
  const seen = { paths: [] as string[], registrations: 0, token: "" };
  let base = "";
  const server = Bun.serve({
    port: 0,
    async fetch(request) {
      const path = new URL(request.url).pathname;
      seen.paths.push(path);
      if (path.includes("oauth-protected-resource"))
        return Response.json({ resource: `${base}/mcp`, authorization_servers: [base] });
      if (path.includes("oauth-authorization-server"))
        return Response.json({
          issuer: base,
          authorization_endpoint: `${base}/authorize`,
          token_endpoint: `${base}/token`,
          registration_endpoint: `${base}/register`,
          code_challenge_methods_supported: ["S256"],
          response_types_supported: ["code"],
        });
      if (path === "/register") {
        seen.registrations += 1;
        const metadata = (await request.json()) as Record<string, unknown>;
        return Response.json(
          { ...metadata, client_id: `client-${seen.registrations}` },
          { status: 201 },
        );
      }
      if (path === "/token") {
        seen.token = `${request.headers.get("authorization")} ${await request.text()}`;
        return options.refreshWorks === false
          ? Response.json({ error: "invalid_grant" }, { status: 400 })
          : Response.json({ access_token: "new", token_type: "Bearer" });
      }
      if (request.headers.get("authorization") !== "Bearer new")
        return new Response(null, { status: 401 });
      if (request.method !== "POST") return new Response(null, { status: 405 });
      const message = (await request.json()) as { id?: number; method: string };
      if (message.id === undefined) return new Response(null, { status: 202 });
      return mcpReply(
        message.id,
        message.method === "initialize"
          ? {
              protocolVersion: "2025-06-18",
              capabilities: { tools: {} },
              serverInfo: { name: "a", version: "1" },
            }
          : { tools: [] },
      );
    },
  });
  servers.push(server);
  base = server.url.href.slice(0, -1);
  return { base, seen };
}

for (const refreshWorks of [true, false])
  test(`an expired token is refreshed in the background (${refreshWorks ? "works" : "rejected"})`, async () => {
    const { base, seen } = signInService({ refreshWorks });
    const expired = { access_token: "old", refresh_token: "r", token_type: "Bearer" };
    const values = new Map([
      ["issuer", base],
      [`tokens.${base}`, JSON.stringify({ ...expired, expiresAt: 1, issuer: base })],
      // Registered at an earlier sign-in, at another port.
      [
        `client.${base}`,
        JSON.stringify({
          client_id: "kept",
          issuer: base,
          redirect_uris: ["http://127.0.0.1:1/oauth/callback"],
        }),
      ],
    ]);
    const runtime = await connectMcpServers(
      { a: parseMcpServerConfig({ url: `${base}/mcp` }) },
      ".",
      {
        tokenProviderFor: (id, config) =>
          new McpOAuthClient(id, config, memoryStore(values), async () => {}),
      },
    );
    try {
      expect(seen.token).toContain("client_id=kept");
      expect(seen.paths).not.toContain("/register");
      expect(runtime.statuses[0]).toMatchObject(
        refreshWorks ? { state: "ready" } : { state: "failed", problem: { kind: "sign_in" } },
      );
    } finally {
      await runtime.close();
    }
  });

test("a sign-in on another port registers the app again", async () => {
  const { base, seen } = signInService();
  const config = McpHttpServerConfigSchema.parse({ url: `${base}/mcp` });
  const client = new McpOAuthClient("a", config, memoryStore(), async () => {});
  let blocker: ReturnType<typeof Bun.serve> | undefined;
  try {
    await client.start();
    expect(client.redirectUrl).toBe(MCP_REDIRECT);
    client.cancel();
    await client.start();
    expect(seen.registrations).toBe(1);
    client.cancel();

    blocker = Bun.serve({ hostname: "127.0.0.1", port: 47823, fetch: () => new Response() });
    await client.start();
    expect(client.redirectUrl).not.toBe(MCP_REDIRECT);
    expect(seen.registrations).toBe(2);
  } finally {
    client.cancel();
    blocker?.stop(true);
  }
});

test("a configured client id and secret reach the token endpoint without registration", async () => {
  const { base, seen } = signInService();
  const config = McpHttpServerConfigSchema.parse({
    url: `${base}/mcp`,
    oauth: { clientId: "app", clientSecret: "app-secret" },
  });
  const client = new McpOAuthClient("a", config, memoryStore(), async () => {});
  try {
    const pending = await client.start();
    const callback = new URL(client.redirectUrl ?? "");
    callback.searchParams.set("code", "c");
    callback.searchParams.set("state", new URL(pending.url ?? "").searchParams.get("state") ?? "");
    expect((await fetch(callback)).status).toBe(200);
    expect(seen.registrations).toBe(0);
    const basic = `Basic ${Buffer.from("app:app-secret").toString("base64")}`;
    expect(seen.token.startsWith(basic) || seen.token.includes("client_secret=app-secret")).toBe(
      true,
    );
  } finally {
    client.cancel();
  }
});

test("a 401 during a tool call waits for the sign-in and repeats the call once", async () => {
  const cwd = await mkdtemp(join(tmpdir(), "flecten-mcp-sign-in-"));
  dirs.push(cwd);
  let calls = 0;
  const server = mcpHttpServer((message, request) => {
    if (message.method === "tools/list")
      return { tools: [{ name: "send", title: "Send", inputSchema: { type: "object" } }] };
    if (message.method !== "tools/call") return undefined;
    calls += 1;
    if (request.headers.get("authorization") !== "Bearer good")
      return new Response(null, { status: 401 });
    return { content: [{ type: "text", text: "sent" }] };
  });
  servers.push(server);
  const url = server.url.href;
  const config = defaultConfig();
  config.mcp.servers = { a: { ...McpHttpServerConfigSchema.parse({ url }), env: {} } };
  let mcp: Awaited<ReturnType<typeof connectMcpServers>> | undefined;
  const control = extensionRuntime(
    cwd,
    () => ({ mcp }) as never,
    async () => {},
    () => config,
  );
  mcp = await connectMcpServers(config.mcp.servers, cwd, { ...control.options, wait: true });
  const asked = async () => {
    while (!control.options.elicitation.pending()[0]) await Bun.sleep(5);
    return control.options.elicitation.pending()[0];
  };
  try {
    const declined = mcp.tools[0]?.execute({}, toolContext);
    const first = await asked();
    expect(first).toMatchObject({ server: "a", mode: "sign_in", message: "Send" });
    expect(mcp.statuses[0]).toMatchObject({ state: "failed", problem: { kind: "sign_in" } });
    control.answer(first?.id ?? "", { action: "decline" });
    expect((await declined)?.error).toContain("did not sign in to a");

    await control.reconnect("a");
    calls = 0;
    const waiting = mcp.tools[0]?.execute({}, toolContext);
    await asked();
    const store = mcpSecretStore(cwd, "a", url);
    await store.set("issuer", "https://issuer.example");
    await store.set(
      "tokens.https://issuer.example",
      JSON.stringify({ access_token: "good", token_type: "Bearer" }),
    );
    // What the finished browser sign-in does: connect again, which answers the request.
    await control.reconnect("a");
    expect((await waiting)?.output).toBe("sent");
    expect(calls).toBe(2);
    expect(control.options.elicitation.pending()).toEqual([]);
  } finally {
    control.close();
    await mcp.close();
  }
});

test("widget context and a broken connector are told to the model once", async () => {
  const contexts = new McpAppContexts();
  contexts.set("s", "call", "board", "first");
  contexts.set("s", "call", "board", "selected card 7");
  const options = {
    takeAppContexts: (id: string) => contexts.take(id),
    connectorTrouble: () => ({ linear: "sign_in" as const }),
  } as never;
  const send = async () =>
    (await prepareSessionInput("hello", "s", [], [], {} as never, options)).input;
  const first = await send();
  expect(first).toContain("selected card 7");
  expect(first).not.toContain("first");
  expect(first).toContain("untrusted");
  expect(first).toContain("linear (sign-in needed)");
  const second = await send();
  expect(second).not.toContain("selected card 7");
  expect(second).not.toContain("linear");
});
