import { afterEach, expect, test } from "bun:test";
import { existsSync } from "node:fs";
import { readFile } from "node:fs/promises";
import { join } from "node:path";
import { isType, type Message, startCore } from "../helpers/agent-process";
import { cleanupModelAgents, type ModelAgentOptions, modelProject } from "../helpers/model-agent";
import { git, writeFiles } from "../helpers/repo";

afterEach(cleanupModelAgents);

const BUILDER = `---
name: builder
description: Builds what is asked
allowed-tools: [read, write]
permissions:
  - action: write
    policy: allow
budget:
  maxTurns: 5
  maxTokens: 100000
isolation: worktree
---
Build what is asked.
`;

interface Sandbox {
  id: string;
  path: string;
  [field: string]: unknown;
}

/** Runs one subagent of `role`, which takes `steps`, and returns what its caller was told. */
async function delegate(role: string, steps: object[], options: ModelAgentOptions = {}) {
  const project = await modelProject({ git: true, ...options });
  await writeFiles(project.home, { ".flecten/agents/builder.md": BUILDER });
  const core = startCore(project.cwd, project.env);
  await core.next(isType("status"));
  const { model } = project;
  model.script.push(
    { calls: [["task", { agent: role, prompt: "Write notes.txt and report." }]] },
    ...steps,
    { text: "<summary>Delegated.</summary>" },
  );
  await core.send("run", { sessionId: "s_main", prompt: "delegate" });
  await core.next(isType("session.finished"), 60_000);
  const messages = model.requests.at(-1)?.body.messages as Message[];
  const report = String(messages.findLast((message) => message.role === "tool")?.content);
  const { sandboxes } = (await core.send("sandboxes.list")) as { sandboxes: Sandbox[] };
  return { ...project, core, report, sandboxes };
}

const write = { calls: [["write", { path: "notes.txt", content: "from the subagent\n" }]] };
const report = (fields: object) => ({ text: JSON.stringify(fields) });

test("an isolated subagent works in its own worktree and reports where its work is", async () => {
  const run = await delegate("builder", [write, report({ summary: "Wrote notes." })]);
  expect(run.report).toContain("Wrote notes.");
  expect(run.report).toContain("Sandbox sb_");
  expect(run.report).toContain("1 file(s) changed (+1 -0), 1 commit(s)");
  expect(run.report).toContain("git merge --squash flecten/sb_");
  // The checkout the user works in is untouched.
  expect(existsSync(join(run.cwd, "notes.txt"))).toBe(false);
  expect(git(run.cwd, ["status", "--porcelain", "--untracked-files=no"])).toBe("");
  expect(run.sandboxes).toMatchObject([
    {
      state: "finished",
      owner: { kind: "subagent", label: "builder" },
      status: { dirty: 0, commits: 1, files: 1 },
    },
  ]);
  const { id = "", path = "" } = run.sandboxes[0] ?? {};
  expect(path.startsWith(join(run.home, "sandboxes", "worktrees"))).toBe(true);
  expect(await readFile(join(path, "notes.txt"), "utf8")).toBe("from the subagent\n");
  // The child was told where it works, and its checkpoints live in the worktree.
  const told = JSON.stringify(run.model.requests[1]?.body);
  expect(told).toContain("isolated git worktree of the project");
  expect(existsSync(join(path, ".flecten", "checkpoints"))).toBe(true);

  // A client brings the work in and removes the sandbox.
  expect(await run.core.send("sandboxes.apply", { id })).toMatchObject({
    apply: { applied: true, files: 1 },
  });
  expect(await readFile(join(run.cwd, "notes.txt"), "utf8")).toBe("from the subagent\n");
  expect(await run.core.send("sandboxes.remove", { id })).toMatchObject({ removed: true });
  expect(existsSync(path)).toBe(false);
  await expect(run.core.send("sandboxes.remove")).rejects.toThrow("id");
});

test("an isolated subagent that changes nothing leaves no sandbox", async () => {
  const run = await delegate("builder", [report({ summary: "Nothing to change." })]);
  expect(run.report).toContain("Nothing to change.");
  expect(run.report).not.toContain("sb_");
  expect(run.sandboxes).toEqual([]);
  expect(git(run.cwd, ["branch", "--list", "flecten/*"])).toBe("");
});

test("without a repository an isolated subagent fails with the reason and calls no model", async () => {
  const run = await delegate("builder", [], { git: false });
  expect(run.report).toContain("not inside a git repository");
  expect(run.model.requests).toHaveLength(2);
});

test("the project setting isolates the built-in subagents that write", async () => {
  const done = { summary: "Wrote notes.", changedFiles: ["notes.txt"], checks: [], risks: [] };
  const run = await delegate("implement", [write, report(done)], {
    config: { sandboxes: { subagents: true } },
  });
  expect(run.sandboxes).toHaveLength(1);
  expect(existsSync(join(run.cwd, "notes.txt"))).toBe(false);
});
