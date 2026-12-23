import { expect, test } from "bun:test";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { z } from "zod";
import { agentTools } from "../../src/app/agent";
import { AgentHost } from "../../src/app/agent/host";
import { conversationOptions } from "../../src/app/conversation-options";
import { toolSearchSection } from "../../src/app/tool-search-section";
import { HarnessConfigSchema, ModelConfigSchema } from "../../src/config/schema";
import { permissionRequest } from "../../src/core/loop/permission-request";
import { toolMessage } from "../../src/core/loop/tool-message";
import { renderContinuation } from "../../src/core/pages/summary";
import { resolveRunTools } from "../../src/core/session/available-tools";
import { SMALL_CONTEXT_WINDOW, toolsWaitUpTo } from "../../src/core/session/model-profile";
import { createSession, type SessionOptions } from "../../src/core/session/session";
import type { Message } from "../../src/core/types";
import { buildAnthropicBody } from "../../src/providers/anthropic-body";
import type { ModelRequest, ProviderRuntime } from "../../src/providers/types";
import { PermissionEngine } from "../../src/security/permissions";
import { ToolRegistry } from "../../src/tools/registry";
import { restoredToolLoads } from "../../src/tools/tool-search";
import { defineTool, type ToolDefinition } from "../../src/tools/types";
import { ReadTracker } from "../../src/tools/util/read-tracker";
import { scriptedProvider } from "../helpers/fake-provider";

const limits = {
  maxOutputBytes: 50_000,
  maxOutputLines: 2000,
  bashTimeoutMs: 1000,
  readLimitLines: 100,
};
const tool = (name: string, extra: Partial<ToolDefinition<unknown>> = {}) =>
  defineTool({
    name,
    description: `Secret description of ${name}.`,
    schema: z.object({ label: z.string().describe("The branch label.").optional() }),
    async execute() {
      return { ok: true, output: `ran ${name}` };
    },
    ...extra,
  });
const tools = () => [
  tool("read"),
  tool("worktree_create", { group: "worktree", loading: "common" }),
  tool("schedule_list", { group: "schedule", loading: "rare" }),
  tool("mcp_docs_find", { source: "mcp", group: "docs" }),
];
const registry = (frontier = false) =>
  new ToolRegistry(tools(), { limits, deferred: true, waitsUpTo: frontier ? "common" : "rare" });
const names = (of: ToolRegistry) => of.specs().map((spec) => spec.name);

async function context() {
  const cwd = await mkdtemp(join(tmpdir(), "flecten-tool-search-"));
  return {
    cwd,
    sessionId: "s_test",
    signal: AbortSignal.timeout(5000),
    logDir: cwd,
    limits,
    reads: new ReadTracker(),
  };
}

test("waiting tools are listed by group and name only, and the list survives a load", async () => {
  const session = registry(true);
  const description = () => session.get("tool_search")?.description ?? "";
  const listed = description();
  expect(listed).toContain("- docs: mcp_docs_find\n- schedule: schedule_list\n");
  expect(listed).toContain("- worktree: worktree_create");
  expect(listed).not.toContain("Secret description");
  const ctx = await context();
  try {
    await session.run({ id: "1", name: "tool_search", args: { names: ["schedule_list"] } }, ctx);
    expect(description()).toBe(listed);
  } finally {
    await rm(ctx.cwd, { recursive: true, force: true });
  }
});

test("more tools wait for frontier models, and most for small windows", () => {
  expect(toolsWaitUpTo("llama-3", "local", 32_000)).toBe("large");
  expect(toolsWaitUpTo("llama-3", "local", SMALL_CONTEXT_WINDOW)).toBe("large");
  expect(toolsWaitUpTo("llama-3", "local", 128_000)).toBe("rare");
  expect(toolsWaitUpTo("claude-opus-5", "anthropic", 200_000)).toBe("common");
});

test("a model switch applies to the next run", () => {
  const source = registry();
  const run = (model: string) =>
    names(
      resolveRunTools(
        { tools: source, cwd: "/tmp", model, providerId: "p", limits, sandbox: undefined },
        true,
        false,
        { headless: false },
      ),
    );
  expect(run("claude-opus-5-6")).toEqual(["read", "tool_search"]);
  expect(run("claude-haiku-4-5")).toEqual(["read", "worktree_create", "tool_search"]);
  expect(run("gpt-6")).toEqual(["read", "tool_search"]);
  expect(new ToolRegistry([tool("read")], { limits, deferred: true }).get("tool_search")).toBe(
    undefined,
  );
});

test("search and exact names load tools and describe them; unknown names get the closest", async () => {
  const session = registry(true);
  const ctx = await context();
  try {
    const result = await session.run(
      { id: "1", name: "tool_search", args: { names: ["schedule_lists"], query: "worktree" } },
      ctx,
    );
    expect(result.output).toContain("Unknown tool: schedule_lists. Closest: schedule_list");
    expect(result.output).toContain("Secret description of worktree_create.");
    expect(result.output).toContain("- label (string, optional): The branch label.");
    expect(names(session)).toEqual(["read", "tool_search", "worktree_create"]);
    // A later load only appends, and leaves the tools that judge the prompt prefix alone.
    const before = session.staticSpecs();
    await session.run({ id: "2", name: "tool_search", args: { names: ["mcp_docs_find"] } }, ctx);
    expect(names(session).at(-1)).toBe("mcp_docs_find");
    expect(session.staticSpecs()).toEqual(before);
  } finally {
    await rm(ctx.cwd, { recursive: true, force: true });
  }
});

test("a call of a waiting tool loads it, and the next call runs", async () => {
  const session = registry();
  const ctx = await context();
  try {
    const call = { id: "1", name: "schedule_list", args: {} };
    expect(session.prepare(call).error).toBeDefined();
    // Preparing again, as the loop does, must not let the refused call through.
    expect(session.prepare(call).error).toBeDefined();
    const refused = await session.run(call, ctx);
    expect(refused.ok).toBe(false);
    expect(refused.error).toContain("loaded now");
    expect(refused.output).toContain("label (string, optional)");
    expect(await session.run({ ...call, id: "2" }, ctx)).toMatchObject({
      ok: true,
      output: "ran schedule_list",
    });
    expect(toolMessage(call, refused).loadedTools).toEqual(["schedule_list"]);
  } finally {
    await rm(ctx.cwd, { recursive: true, force: true });
  }
});

test("loaded tools restore from old catalog calls, summaries and new results", () => {
  const history: Message[] = [
    {
      role: "user",
      content: "summary",
      contextSummary: {
        page: 1,
        fields: { changed: "", where: "", rules: "", next: "", risks: "" },
        activeMcpTools: ["mcp_a"],
      },
    },
    {
      role: "assistant",
      content: "",
      reasoning: "",
      toolCalls: [
        { id: "old", name: "tool_catalog", args: { operation: "activate", names: ["mcp_b"] } },
        { id: "bad", name: "tool_catalog", args: { operation: "activate", names: ["mcp_c"] } },
      ],
    },
    { role: "tool", toolCallId: "old", name: "tool_catalog", content: "ok" },
    { role: "tool", toolCallId: "bad", name: "tool_catalog", content: "no", isError: true },
    { role: "tool", toolCallId: "new", name: "x", content: "", loadedTools: ["schedule_list"] },
  ];
  expect(restoredToolLoads(history)).toEqual(["mcp_a", "mcp_b", "schedule_list"]);
  const summary = history[0]?.role === "user" ? history[0].contextSummary : undefined;
  if (!summary) throw new Error("fixture");
  expect(renderContinuation(summary)).toContain(
    "still loaded in this chat, so call them without searching again: mcp_a.",
  );
  expect(registry().forSession(history).loadedTools()).toEqual(["schedule_list"]);
});

test("a risk asks where writes are allowed, also for a tool that needs no other prompt", async () => {
  const risky = tool("note_delete", {
    permission: () => null,
    risk: () => ({ label: "Delete a note", detail: "Plan" }),
  });
  const quiet = tool("pane_open", { permission: () => null });
  const ctx = await context();
  try {
    const request = await permissionRequest({ id: "1", name: risky.name, args: {} }, risky, ctx);
    if (!request) throw new Error("expected a request");
    expect(request).toMatchObject({ action: "write", safety: "bounded" });
    const engine = new PermissionEngine({ rules: [{ action: "write", policy: "allow" }] });
    expect(engine.check(request).policy).toBe("ask");
    expect(await permissionRequest({ id: "2", name: quiet.name, args: {} }, quiet, ctx)).toBe(
      undefined,
    );
  } finally {
    await rm(ctx.cwd, { recursive: true, force: true });
  }
});

test("the Talker gets its tools and the Worker does not get Talker-only ones", async () => {
  const ctx = await context();
  const source = new ToolRegistry(
    [
      tool("read"),
      tool("pane_open", { roles: ["talker"] }),
      tool("note_add", { roles: ["talker", "worker"] }),
      tool("job_start"),
    ],
    { limits, deferred: true },
  );
  try {
    const roles = await conversationOptions(
      { tools: source, cwd: ctx.cwd, limits } as unknown as SessionOptions,
      HarnessConfigSchema.parse({ useDefaults: false }),
      [],
      async () => undefined,
      null,
    );
    const talker = names(roles.talker.tools);
    const worker = names(roles.worker.tools);
    expect(talker).toContain("pane_open");
    expect(talker).toContain("note_add");
    expect(talker).not.toContain("job_start");
    expect(worker).not.toContain("pane_open");
    expect(worker).toContain("note_add");
    expect(worker).toContain("job_start");
    expect(agentTools(new AgentHost()).every((entry) => entry.app)).toBe(true);
  } finally {
    await rm(ctx.cwd, { recursive: true, force: true });
  }
});

const runtime = (baseUrl: string, compat?: { deferTools: boolean }): ProviderRuntime => ({
  providerId: "anthropic",
  protocol: "anthropic-messages",
  baseUrl,
  headers: {},
  config: { protocol: "anthropic-messages", baseUrl, models: {} } as ProviderRuntime["config"],
  modelConfig: () => (compat ? ModelConfigSchema.parse({ compat }) : undefined),
});

test("Claude gets waiting tools deferred and a load as references, also after compaction", async () => {
  const session = registry(true);
  const ctx = await context();
  try {
    const search = { id: "s", name: "tool_search", args: { names: ["schedule_list", "nope"] } };
    const loaded = toolMessage(search, await session.run(search, ctx));
    const history: Message[] = [
      { role: "user", content: "go" },
      { role: "assistant", content: "", reasoning: "", toolCalls: [search] },
      loaded,
    ];
    const request = (messages: Message[], model = "claude-sonnet-5-6"): ModelRequest => ({
      model,
      system: "s",
      messages,
      ...session.modelTools(),
      maxTokens: 100,
    });
    type Body = {
      tools: { name: string; defer_loading?: boolean; cache_control?: unknown }[];
      messages: { content: Record<string, unknown>[] }[];
    };
    const body = (of: ModelRequest, at = "https://api.anthropic.com", compat?: boolean) =>
      buildAnthropicBody(
        of,
        runtime(at, compat === undefined ? undefined : { deferTools: compat }),
      ) as unknown as Body;
    const deferred = (of: Body) => of.tools.filter((t) => t.defer_loading).map((t) => t.name);

    const native = body(request(history));
    expect(deferred(native)).toEqual(["mcp_docs_find", "schedule_list", "worktree_create"]);
    expect(native.tools.some((t) => t.defer_loading && t.cache_control)).toBe(false);
    const blocks = native.messages.at(-1)?.content ?? [];
    expect(blocks[0]).toMatchObject({
      type: "tool_result",
      content: [{ type: "tool_reference", tool_name: "schedule_list" }],
    });
    expect(blocks[1]).toMatchObject({
      type: "text",
      text: expect.stringContaining("Unknown tool: nope"),
    });

    // Compaction dropped the result that held the reference.
    const compacted = body(request([{ role: "user", content: "summary" }]));
    expect(deferred(compacted)).toEqual(["mcp_docs_find", "worktree_create"]);
    expect(compacted.tools.map((t) => t.name)).toContain("schedule_list");

    for (const plain of [
      body(request(history), "https://gateway.example"),
      body(request(history, "claude-sonnet-4-20250514")),
      body(request(history), "https://api.anthropic.com", false),
    ]) {
      expect(deferred(plain)).toEqual([]);
      expect(plain.tools.map((t) => t.name)).not.toContain("worktree_create");
      expect(plain.messages.at(-1)?.content[0]?.content).toBe(loaded.content);
    }
    expect(deferred(body(request(history), "https://gateway.example", true))).toHaveLength(3);
  } finally {
    await rm(ctx.cwd, { recursive: true, force: true });
  }
});

test("the prompt section is there with tool_search and names waiting groups for weaker models", () => {
  const section = (of: ToolRegistry) => toolSearchSection(of, of.waitsUpTo !== "rare")?.text;
  const weaker = section(registry()) ?? "";
  expect(weaker).toContain("`tool_search` lists the names");
  // A connected server first, then built-in groups; nothing a server wrote gets in.
  expect(weaker).toContain("- docs, a connected server, for example `mcp_docs_find`.");
  expect(weaker).toContain("- schedule, for example `schedule_list`: Secret description of");
  expect(weaker).not.toContain("- worktree");
  expect(section(registry(true))).not.toContain("connected server");
  expect(section(new ToolRegistry([tool("read")], { limits, deferred: true }))).toBeUndefined();
});

test("a query naming a small group loads all of it", async () => {
  const group = (name: string) => tool(name, { group: "worktree", loading: "rare" });
  const members = ["worktree_a", "worktree_b", "worktree_c"].map(group);
  const session = new ToolRegistry(members, { limits, deferred: true });
  const ctx = await context();
  try {
    await session.run({ id: "1", name: "tool_search", args: { query: "worktree", limit: 1 } }, ctx);
    expect(session.loadedTools().sort()).toEqual(["worktree_a", "worktree_b", "worktree_c"]);
  } finally {
    await rm(ctx.cwd, { recursive: true, force: true });
  }
});

test("the next message says which connector tools came or went, and only then", async () => {
  const cwd = await mkdtemp(join(tmpdir(), "flecten-connectors-"));
  const answer = [
    { type: "text" as const, delta: "<summary>Done.</summary>" },
    { type: "done" as const, reason: "end" as const },
  ];
  const provider = scriptedProvider([answer, answer, answer]);
  const of = (...mcp: string[]) =>
    new ToolRegistry(
      [tool("read"), ...mcp.map((name) => tool(name, { source: "mcp", group: "docs" }))],
      { limits, deferred: true },
    );
  const session = createSession({
    cwd,
    provider,
    providerId: "scripted",
    model: provider.model,
    tools: of("mcp_docs_find"),
    system: "Test.",
    limits,
    maxOutputTokens: 1000,
    context: { window: 100_000, reserve: 1000 },
    loop: { maxTurns: 3, continuations: 0, parallelTools: false },
    logDir: () => cwd,
  });
  const sent = async (run: number) => {
    await session.send({ type: "run", sessionId: "s_connectors", prompt: `Message ${run}` });
    const user = provider.requests[run]?.messages.findLast((m) => m.role === "user");
    return user?.role === "user" ? user.content : "";
  };
  try {
    expect(await sent(0)).not.toContain("Connector tools");
    session.update({ tools: of("mcp_docs_send") });
    const changed = await sent(1);
    expect(changed).toContain(
      "Connector tools that appeared since your last message, ready to load by name with `tool_search`: mcp_docs_send.",
    );
    expect(changed).toContain("Connector tools that are gone: mcp_docs_find.");
    // The listing the chat started with stays, or the cached prefix and Claude's thinking go.
    const listed = provider.requests.map(({ tools }) => JSON.stringify(tools));
    expect(listed[0]).toContain("mcp_docs_find");
    expect(listed[1]).toBe(listed[0]);
    expect(await sent(2)).not.toContain("Connector tools");
  } finally {
    await session.dispose();
    await rm(cwd, { recursive: true, force: true });
  }
});

test("loading a tool again keeps its place and is not reported as a load", async () => {
  const session = registry().forSession([]);
  const ctx = await context();
  const search = (names: string[]) =>
    session.run({ id: "1", name: "tool_search", args: { names } }, ctx);
  try {
    await search(["schedule_list", "mcp_docs_find"]);
    const before = names(session);
    const again = await search(["schedule_list"]);
    expect(again).toMatchObject({ ok: true, data: { loaded: [] } });
    expect(again.output).toContain("schedule_list is already available");
    expect(names(session)).toEqual(before);
  } finally {
    await rm(ctx.cwd, { recursive: true, force: true });
  }
});
