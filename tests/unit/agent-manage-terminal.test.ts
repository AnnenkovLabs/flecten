import { afterAll, beforeAll, describe, expect, test } from "bun:test";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { AgentHost } from "../../src/app/agent/host";
import { terminalTools } from "../../src/app/agent/terminal";
import { IdeTerminal } from "../../src/app/ide-terminal";
import type { ToolContext } from "../../src/tools/types";

let cwd = "";
let hub: IdeTerminal;
const host = new AgentHost();

beforeAll(async () => {
  cwd = await mkdtemp(join(tmpdir(), "agent-terminal-"));
  hub = new IdeTerminal(cwd, () => ({ shell: Bun.which("bash") ?? "/bin/sh" }));
  host.attach({
    command: async (_type, args) => ({ terminal: await hub.command(args) }),
    broadcast: () => {},
  });
});

afterAll(async () => {
  await hub.dispose();
  await rm(cwd, { recursive: true, force: true });
});

async function run(name: string, args: unknown, extra: Partial<ToolContext> = {}) {
  const tool = terminalTools(host).find((entry) => entry.name === name);
  if (!tool) throw new Error(`no tool ${name}`);
  const context = { cwd, sessionId: "s_1", signal: new AbortController().signal, ...extra };
  return tool.execute(tool.schema.parse(args), context as ToolContext);
}

const tabs = async () => (await hub.command({ action: "list" })).tabs ?? [];

async function atPrompt(id: string) {
  for (let attempt = 0; attempt < 50; attempt++) {
    if ((await tabs()).find((tab) => tab.id === id)?.busy === false) return;
    await Bun.sleep(100);
  }
  throw new Error(`tab ${id} never returned to its prompt`);
}

// Foreground detection needs /proc; other systems always open a new tab.
describe.skipIf(process.platform !== "linux")("agent terminal tools", () => {
  test("never types into or stops a tab the user opened", async () => {
    const user = (await hub.command({ action: "create" })).tab?.id ?? "";
    await expect(run("user_terminal_run", { command: "echo no", tab: user })).rejects.toThrow(
      "not opened by user_terminal_run",
    );
    expect((await run("user_terminal_stop", { tab: user })).ok).toBe(false);
    expect((await tabs()).find((tab) => tab.id === user)?.running).toBe(true);
  });

  test("leaves a busy tab and half-typed text alone", async () => {
    const opened = await run("user_terminal_run", { command: "echo first" });
    expect(opened.output).toContain("first");
    const id = (await tabs()).find((tab) => tab.openedByAgent)?.id ?? "";
    await atPrompt(id);

    await hub.command({ action: "write", id, data: "rm -rf " });
    await expect(run("user_terminal_run", { command: "echo no", tab: id })).rejects.toThrow(
      "typed text",
    );
    await hub.command({ action: "write", id, data: "\x03" });
    // The shell drops input that arrives while it handles the interrupt.
    await Bun.sleep(500);

    await run("user_terminal_run", { command: "sleep 20", tab: id });
    await expect(run("user_terminal_run", { command: "echo no", tab: id })).rejects.toThrow(
      "program is running",
    );
    expect((await run("user_terminal_stop", { tab: id })).ok).toBe(true);
  }, 30_000);

  test("refuses while the shell sandbox is on", async () => {
    const before = (await tabs()).length;
    const result = await run(
      "user_terminal_run",
      { command: "echo no" },
      { osSandbox: { enabled: true } as ToolContext["osSandbox"] },
    );
    expect(result.ok).toBe(false);
    expect((await tabs()).length).toBe(before);
  });
});
