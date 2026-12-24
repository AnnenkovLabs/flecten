import { afterEach, expect, test } from "bun:test";
import { mkdtemp, readdir, readFile, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { saveProjectTrust } from "../../src/app/project-trust";
import { createHandlers } from "../../src/app/server-handlers";
import type { Handler } from "../../src/app/server-session-handlers";
import { createAppService } from "../../src/app/service";
import { defaultConfig } from "../../src/config/defaults";
import { loadConfig } from "../../src/config/load";
import { McpHttpServerConfigSchema } from "../../src/mcp/config";
import { mcpHttpServer } from "../fixtures/mcp-http-server";

const dirs: string[] = [];
const servers: Array<ReturnType<typeof Bun.serve>> = [];
afterEach(async () => {
  for (const server of servers.splice(0)) server.stop(true);
  await Promise.all(dirs.splice(0).map((dir) => rm(dir, { recursive: true, force: true })));
});

async function setup(mcp: ReturnType<typeof defaultConfig>["mcp"]["servers"] = {}) {
  const cwd = await mkdtemp(join(tmpdir(), "flecten-mcp-service-"));
  dirs.push(cwd);
  const config = defaultConfig();
  config.conversation = { enabled: false };
  config.catalog.autoRefresh = false;
  config.skills = { sources: ["project-flecten"], builtin: false };
  config.mcp.servers = mcp;
  await Bun.write(join(cwd, "flecten.config.json"), JSON.stringify(config));
  saveProjectTrust(cwd, cwd, "trusted");
  const started = Date.now();
  const service = await createAppService(cwd);
  const startup = Date.now() - started;
  const handlers = createHandlers(service, () => undefined);
  // biome-ignore lint/suspicious/noExplicitAny: each command answers with its own shape.
  const send = async (command: Record<string, unknown>): Promise<any> =>
    (handlers as Record<string, Handler>)[command.type as string]?.(
      command as Parameters<Handler>[0],
    );
  const settled = async (id: string) => {
    for (;;) {
      const { mcp } = await send({ type: "mcp.status" });
      const server = mcp.servers.find((entry: { id: string }) => entry.id === id);
      if (server?.state !== "connecting") return server;
      await Bun.sleep(20);
    }
  };
  return { cwd, service, send, settled, startup };
}

test("add, turn a tool off and remove a server without its key reaching the settings file", async () => {
  const { cwd, service, send, settled } = await setup();
  const file = () => readFile(join(cwd, "flecten.config.json"), "utf8");
  try {
    const added = await send({
      type: "mcp.add",
      draft: {
        id: "fx",
        name: "Fixture",
        server: {
          kind: "local",
          command: process.execPath,
          args: [join(import.meta.dir, "../fixtures/mcp-stdio-server.ts")],
          // biome-ignore lint/suspicious/noTemplateCurlyInString: a placeholder of the draft.
          env: { API_TOKEN: "${token}" },
        },
        fields: [{ key: "token", label: "Token", required: true, secret: true }],
      },
      values: { token: "key-that-stays-secret" },
    });
    expect(added.id).toBe("fx");
    expect(await settled("fx")).toMatchObject({ state: "ready", name: "Fixture" });
    expect(await file()).not.toContain("key-that-stays-secret");
    expect((await loadConfig(cwd)).mcp.servers.fx).toMatchObject({
      env: { API_TOKEN: "key-that-stays-secret" },
    });
    expect((await send({ type: "mcp.detail", id: "fx" })).mcpDetail.values).toEqual(["API_TOKEN"]);

    const offered = service.info().mcp.tools;
    await send({ type: "mcp.access", id: "fx", tools: ["echo"], access: "off" });
    expect(service.info().mcp.tools).toBe(offered - 1);
    const asked = await send({ type: "mcp.access", id: "fx", tools: ["write"], access: "ask" });
    expect(asked.mcp.servers[0].tools).toContainEqual(
      expect.objectContaining({ name: "write", access: "ask" }),
    );
    expect((await loadConfig(cwd)).permissions?.rules).toContainEqual({
      action: "mcp",
      tool: "mcp_fx_write",
      policy: "ask",
    });

    await send({ type: "mcp.remove", id: "fx" });
    const after = await loadConfig(cwd);
    expect(after.mcp.servers).toEqual({});
    expect(after.permissions?.rules ?? []).toEqual([]);
    expect(
      await readFile(join(cwd, ".flecten", "secrets.json"), "utf8").catch(() => ""),
    ).not.toContain("key-that-stays-secret");
  } finally {
    await service.dispose();
  }
});

test("a widget opens, calls its own tool and stays readable while the server is off", async () => {
  const schema = { type: "object", properties: {} };
  const page = "<!doctype html><p>board</p>";
  const server = mcpHttpServer(
    (message) => {
      if (message.method === "tools/list")
        return {
          tools: [
            { name: "show", inputSchema: schema, _meta: { ui: { resourceUri: "ui://board/a" } } },
            { name: "refresh", inputSchema: schema, _meta: { ui: { visibility: ["app"] } } },
            { name: "think", inputSchema: schema, _meta: { ui: { visibility: ["model"] } } },
          ],
        };
      if (message.method === "tools/call") return { content: [{ type: "text", text: "fresh" }] };
      if (message.method === "resources/list") return { resources: [] };
      if (message.method === "resources/read")
        return {
          contents: [
            {
              uri: "ui://board/a",
              mimeType: "text/html ; charset=utf-8; profile=mcp-app",
              blob: Buffer.from(page).toString("base64"),
              _meta: { ui: { prefersBorder: true } },
            },
          ],
        };
      return undefined;
    },
    { capabilities: { tools: {}, resources: {} } },
  );
  servers.push(server);
  const url = server.url.href;
  const { cwd, service, send, settled } = await setup({
    board: { ...McpHttpServerConfigSchema.parse({ url }), env: {} },
  });
  const open = { type: "mcp.app.open", server: "board", uri: "ui://board/a" };
  const call = (tool: string) => send({ type: "mcp.app.call", server: "board", tool, args: {} });
  try {
    await settled("board");
    await send({
      type: "mcp.app.context",
      sessionId: "s",
      callId: "c",
      server: "board",
      text: "card 7",
    });
    expect(service.extensions.sessionOptions.takeAppContexts("s")).toMatchObject([
      { kind: "mcp-app", source: "board" },
    ]);
    expect((await send(open)).mcpApp).toEqual({ html: page, prefersBorder: true, saved: false });
    expect((await call("refresh")).mcpResult.content).toEqual([{ type: "text", text: "fresh" }]);
    await expect(call("think")).rejects.toThrow("cannot call");
    await send({ type: "mcp.access", id: "board", tools: ["refresh"], access: "off" });
    await expect(call("refresh")).rejects.toThrow("turned off");

    await send({
      type: "mcp.edit",
      id: "board",
      edit: { clientId: "app", clientSecret: "client-secret-value" },
    });
    const file = await readFile(join(cwd, "flecten.config.json"), "utf8");
    expect(file).not.toContain("client-secret-value");
    expect((await loadConfig(cwd)).mcp.servers.board).toMatchObject({
      oauth: { clientId: "app", clientSecret: "client-secret-value" },
    });
    expect((await send({ type: "mcp.detail", id: "board" })).mcpDetail).toMatchObject({
      clientId: "app",
      clientSecret: true,
      redirect: "http://127.0.0.1:47823/oauth/callback",
    });

    await send({ type: "mcp.edit", id: "board", edit: { enabled: false } });
    expect((await send(open)).mcpApp).toEqual({ html: page, prefersBorder: true, saved: true });
    await send({ type: "mcp.remove", id: "board" });
    expect(await readdir(join(cwd, ".flecten", "mcp-apps"))).toEqual([]);
  } finally {
    await service.dispose();
  }
});

test("start-up does not wait for a slow server, whose tool appears later", async () => {
  const server = mcpHttpServer(async (message) => {
    if (message.method === "initialize") await Bun.sleep(5000);
    if (message.method === "tools/list")
      return { tools: [{ name: "late", inputSchema: { type: "object", properties: {} } }] };
    return undefined;
  });
  servers.push(server);
  const { service, settled, startup } = await setup({
    slow: { ...McpHttpServerConfigSchema.parse({ url: server.url.href }), env: {} },
  });
  try {
    expect(startup).toBeLessThan(2000);
    expect(service.info().mcp.tools).toBe(0);
    await settled("slow");
    expect(service.info().mcp.tools).toBe(1);
  } finally {
    await service.dispose();
  }
}, 20_000);
