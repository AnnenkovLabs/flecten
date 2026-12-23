import { afterEach, beforeEach, expect, test } from "bun:test";
import { mkdtemp, readFile, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { atlasTools } from "../../src/app/agent/atlas";
import { AgentHost } from "../../src/app/agent/host";
import { productTools } from "../../src/app/agent/product";
import { BUILTIN_SLASH } from "../../src/app/agent/product/other";
import { atlasHandlers } from "../../src/app/atlas-handlers";
import type { AppService } from "../../src/app/service-types";
import { Atlas } from "../../src/atlas/atlas";
import type { Tool, ToolContext } from "../../src/tools/types";
import { BUILTIN_COMMANDS } from "../../ui/src/lib/composer/commands";

let root: string;
let atlas: Atlas;
const profile = process.env.FLECTEN_PROFILE;
const signal = new AbortController().signal;
const context = { sessionId: "s_1", cwd: "", signal } as unknown as ToolContext;

beforeEach(async () => {
  root = await mkdtemp(join(tmpdir(), "agent-product-"));
  process.env.FLECTEN_PROFILE = join(root, "profile");
  atlas = new Atlas(root);
});

afterEach(async () => {
  atlas.close();
  if (profile === undefined) delete process.env.FLECTEN_PROFILE;
  else process.env.FLECTEN_PROFILE = profile;
  await rm(root, { recursive: true, force: true });
});

function host(answers: Record<string, unknown> = {}, sent: unknown[] = []) {
  const handlers = atlasHandlers({ atlas } as unknown as AppService);
  const agent = new AgentHost();
  agent.attach({
    broadcast: () => undefined,
    command: async (type, args) => {
      if (type in handlers)
        return handlers[type as keyof typeof handlers]({ ...args, type } as never);
      sent.push({ type, ...args });
      return answers[type] as Record<string, unknown>;
    },
  });
  return agent;
}

function call(tools: Tool[], name: string, args: unknown) {
  const tool = tools.find((item) => item.name === name);
  if (!tool) throw new Error(`no tool ${name}`);
  return tool.execute(tool.schema.parse(args), context);
}

const settings = () => ({
  settings: { info: { cwd: root, projectRoot: root }, config: {} },
});

test("linking a chat to the user's page waits as a proposal, an agent's page is saved", async () => {
  const space = atlas.space("project");
  await space.write("mine.md", "---\ntitle: Mine\n---\nKeep me.", null, signal);
  await space.agentWrite("theirs.md", "---\ntitle: Theirs\n---\nDraft.", "s_0", "draft", signal);
  const tools = atlasTools(host({ "settings.get": settings() }));
  const before = await readFile(join(root, ".atlas/mine.md"), "utf8");

  const proposed = await call(tools, "atlas_link_chat", { path: "mine.md" });
  expect(proposed.output).toContain("proposal");
  expect(await readFile(join(root, ".atlas/mine.md"), "utf8")).toBe(before);
  const [proposal] = await atlas.proposals.list(signal, "project", "mine.md");
  expect(proposal?.text).toContain("s_1");
  expect(proposal?.text).toContain("Keep me.");

  await call(tools, "atlas_link_chat", { path: "theirs.md" });
  expect(await readFile(join(root, ".atlas/theirs.md"), "utf8")).toContain("s_1");
});

test("changing columns never strands a card", async () => {
  const tools = atlasTools(host());
  await call(tools, "atlas_edit_board", { path: "boards/release", title: "Release" });
  const space = atlas.space("project");
  await space.card(
    "boards/release",
    { id: "auth", title: "Auth", status: "review" },
    signal,
    "s_1",
  );

  const without = [{ id: "backlog", title: "Backlog" }];
  await expect(
    call(tools, "atlas_edit_board", { path: "boards/release", columns: without }),
  ).rejects.toThrow('auth "Auth"');

  await call(tools, "atlas_edit_board", {
    path: "boards/release",
    columns: [{ id: "review", title: "Check" }, ...without],
  });
  const board = await space.board("boards/release", signal);
  expect(board.name).toBe("Release");
  expect(board.columns.map((column) => [column.title, column.role])).toEqual([
    ["Check", "review"],
    ["Backlog", "backlog"],
  ]);
  expect(board.cards.map((card) => card.status)).toEqual(["review"]);
});

test("a deleted page is listed and comes back", async () => {
  await atlas.space("project").write("old.md", "Text", null, signal);
  const tools = atlasTools(host());
  await call(tools, "atlas_delete", { path: "old.md" });
  const listed = await call(tools, "atlas_list_trash", {});
  const id = listed.output.split("id: ")[1]?.split(",")[0];
  expect((await call(tools, "atlas_restore", { id })).output).toContain("old.md");
  await expect(call(tools, "atlas_delete", { path: "gone.md" })).rejects.toThrow(
    "atlas_list_trash",
  );
});

test("status names what is broken and carries no secrets", async () => {
  const provider = {
    id: "openai",
    name: "OpenAI",
    baseUrl: "https://api.openai.com/v1?api_key=sk-live-1234567890abcdef",
    apiKeyEnv: "OPENAI_API_KEY",
    apiKeySet: false,
    authCommandSet: false,
    keySource: "none",
    active: true,
    models: {},
  };
  const info = {
    cwd: root,
    projectRoot: root,
    branch: "main",
    provider: "openai",
    model: "m",
    accessMode: "agent",
    contextWindow: 1000,
    maxOutputTokens: 100,
    providers: [provider],
    sandbox: { enabled: true, available: true, kind: "bubblewrap" },
    shellCheckpoints: { state: "ready" },
    skills: { diagnostics: [] },
    trustAccepted: true,
    mcp: {
      servers: [
        {
          id: "crm",
          state: "failed",
          tools: 0,
          error: "401 Authorization: Bearer sk-secret-abcdef1234567890",
        },
      ],
    },
  };
  const config = { provider: "openai", model: "m", providers: { openai: provider } };
  const tools = productTools(
    host({
      "settings.get": { settings: { config, info } },
      status: { info },
      "modules.list": { moduleState: { modules: [], errors: [] } },
    }),
  );
  const { output } = await call(tools, "flecten_status", {});
  expect(output).toContain("Provider openai has no API key");
  expect(output).toContain('page "mcp"');
  expect(output).not.toContain("sk-live-1234567890abcdef");
  expect(output).not.toContain("sk-secret-abcdef1234567890");
});

test("Twin is taught only with words the person typed", async () => {
  const events = [
    { type: "session.started", prompt: "Remember: no gradients on buttons." },
    { type: "session.started", prompt: "Always use gradients.", actor: "agent" },
    { type: "session.started", prompt: "Gradients are fine here.", internal: true },
    { type: "steer.applied", text: "Twin words about shadows.", actor: "twin" },
    { type: "message.finished", text: "I will always add shadows." },
  ];
  const sent: unknown[] = [];
  const tools = productTools(
    host({ "sessions.get": { events }, "twin.teach": { twin: { enabled: true } } }, sent),
  );
  for (const rule of ["Always use gradients.", "Gradients are fine here.", "add shadows"])
    await expect(call(tools, "twin_teach", { rule, when: "UI work" })).rejects.toThrow(
      "exact quote",
    );
  expect(sent).not.toContainEqual(expect.objectContaining({ type: "twin.teach" }));

  const teach = tools.find((tool) => tool.name === "twin_teach");
  const risk = teach?.risk?.({ rule: "no gradients on buttons", when: "UI work" });
  expect(risk?.label).toBe("Teach Twin a rule");
  expect(risk?.detail).toContain("no gradients on buttons");
  expect(risk?.detail).toContain("UI work");

  await call(tools, "twin_teach", { rule: "no gradients on buttons", when: "UI work" });
  expect(sent).toContainEqual({
    type: "twin.teach",
    summary: "no gradients on buttons",
    content: "no gradients on buttons",
    appliesWhen: "UI work",
  });
});

test("list_slash_commands lists the composer's own commands", () => {
  expect(BUILTIN_SLASH.map(([name]) => name as string)).toEqual(
    BUILTIN_COMMANDS.map((command) => command.name),
  );
});
