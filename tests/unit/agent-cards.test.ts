import { afterEach, beforeEach, describe, expect, test } from "bun:test";
import { mkdtemp, rm, symlink, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { readCard } from "../../shared/agent-cards";
import { cardTools } from "../../src/app/agent/cards";
import { AgentHost } from "../../src/app/agent/host";
import { permissionRequest } from "../../src/core/loop/permission-request";
import { geminiSchema, strictSchema } from "../../src/providers/schema";
import type { ToolContext } from "../../src/tools/types";
import {
  actionCard,
  bySeverity,
  chapterTitle,
  chatState,
  moduleState,
} from "../../ui/src/lib/agent-cards/state";
import type { RunAction } from "../../ui/src/lib/types";

const entry = {
  source: "bundled",
  name: "kanban-sync",
  title: "Kanban sync",
  publisher: "Acme",
  category: "workflow",
  description: "Keeps the board in step with issues.",
  version: "1.0.0",
  revision: "a".repeat(64),
  requires: [],
  capabilities: [],
  native: false,
  interface: false,
};

function toolsWith(entries: unknown[]) {
  const host = new AgentHost();
  host.attach({
    broadcast: () => {},
    command: async () => ({
      moduleMarketplace: { sources: [], entries, errors: [] },
      moduleState: { revision: 0, modules: [], active: [], surfaces: [], errors: [] },
    }),
  });
  return new Map(cardTools(host).map((tool) => [tool.name, tool]));
}

let cwd = "";
let outside = "";
beforeEach(async () => {
  cwd = await mkdtemp(join(tmpdir(), "cards-"));
  outside = await mkdtemp(join(tmpdir(), "cards-outside-"));
});
afterEach(async () => {
  await rm(cwd, { recursive: true, force: true });
  await rm(outside, { recursive: true, force: true });
});

function run(name: string, args: unknown, entries: unknown[] = []) {
  const tool = toolsWith(entries).get(name);
  if (!tool) throw new Error(`no tool ${name}`);
  const context = { cwd, sessionId: "s_1", signal: new AbortController().signal };
  return tool.execute(tool.schema.parse(args), context as unknown as ToolContext);
}

describe("card tools", () => {
  test("have schemas every provider accepts", () => {
    const tools = [...toolsWith([]).values()];
    expect(tools).toHaveLength(7);
    for (const tool of tools) {
      expect(strictSchema(tool.parameters).strict).toBe(true);
      expect(geminiSchema(tool.parameters).type).toBe("object");
      expect(tool.description.length).toBeGreaterThan(0);
    }
  });

  test("an empty catalog says so and where to add one", async () => {
    const result = await run("module_search", { query: "board" });
    expect(result.output).toContain("The bundled catalog is empty");
    expect(result.output).toContain("Catalog sources");
  });

  test("a found module becomes a card; an unknown id does not", async () => {
    const found = await run("module_search", { query: "board issues" }, [entry]);
    expect(found.output).toContain("id: kanban-sync");
    const shown = await run("module_suggest", { modules: ["kanban-sync"], reason: "Fits." }, [
      entry,
    ]);
    expect(readCard("module_suggest", shown.data)?.kind).toBe("module_cards");
    await expect(run("module_suggest", { modules: ["nope"], reason: "Fits." })).rejects.toThrow(
      "module_search",
    );
  });

  test("sends project files and refuses everything outside", async () => {
    await writeFile(join(cwd, "report.md"), "done");
    await writeFile(join(outside, "private.txt"), "secret");
    await symlink(join(outside, "private.txt"), join(cwd, "link.txt"));
    const sent = await run("send_file", { paths: ["report.md"] });
    expect(readCard("send_file", sent.data)).toMatchObject({
      kind: "file_cards",
      files: [{ shown: "report.md", bytes: 4, outside: false }],
    });
    for (const path of [join(outside, "private.txt"), "link.txt", "missing.md", "."])
      await expect(run("send_file", { paths: ["report.md", path] })).rejects.toThrow();
  });

  test("send_file paths reach the permission and sandbox checks like a read", async () => {
    const tool = toolsWith([]).get("send_file");
    if (!tool) throw new Error("no send_file");
    const request = await permissionRequest(
      { id: "1", name: "send_file", args: { paths: ["a.md", join(outside, "b.md")] } },
      tool,
      { cwd, sessionId: "s_1" } as unknown as ToolContext,
    );
    expect(request?.action).toBe("read");
    expect(request?.paths).toContain(join(cwd, "a.md"));
    expect(request?.paths).toContain(join(outside, "b.md"));
    expect(request?.safety).toBe("unbounded");
  });

  test("a suggested chat carries its own id and starts nothing", async () => {
    const result = await run("suggest_new_chat", {
      title: "Fix flake",
      brief: "Fix the flaky test.",
    });
    const card = readCard("suggest_new_chat", result.data);
    expect(card?.kind === "chat_card" && card.chatId.startsWith("s_")).toBe(true);
  });
});

const action = (tool: string, resultData: unknown, state: RunAction["state"] = "succeeded") =>
  ({ id: tool, tool, state, detail: { resultData } }) as unknown as RunAction;

describe("card state", () => {
  const chapter = { kind: "chapter_card", title: "Release" };

  test("only a finished card tool with good data draws", () => {
    expect(actionCard(action("mark_chapter", chapter))?.kind).toBe("chapter_card");
    expect(actionCard(action("mark_chapter", chapter, "failed"))).toBeUndefined();
    expect(actionCard(action("mark_chapter", { kind: "chapter_card" }))).toBeUndefined();
    expect(actionCard(action("mcp__x__y", chapter))).toBeUndefined();
    expect(actionCard(action("send_file", chapter))).toBeUndefined();
    expect(chapterTitle([action("read", {}), action("mark_chapter", chapter)])).toBe("Release");
  });

  test("truth wins over what was clicked", () => {
    const facts = { installing: true, error: "x", listed: true, loading: false };
    expect(moduleState({ ...facts, installed: true })).toBe("installed");
    expect(moduleState({ ...facts, installed: false })).toBe("installing");
    expect(moduleState({ ...facts, installed: false, installing: false })).toBe("failed");
    expect(moduleState({ ...facts, installed: false, installing: false, error: undefined })).toBe(
      "install",
    );
    expect(chatState({ exists: true, starting: true, error: "x" })).toBe("open");
    expect(chatState({ exists: undefined, starting: false, error: undefined })).toBe("checking");
    expect(chatState({ exists: false, starting: false, error: undefined })).toBe("start");
  });

  test("findings read worst first", () => {
    const finding = { file: "a.ts", line: 1, summary: "s", failure: "f" };
    const sorted = bySeverity([
      { ...finding, severity: "low" },
      { ...finding, severity: "critical" },
    ]);
    expect(sorted.map((item) => item.severity)).toEqual(["critical", "low"]);
  });
});
