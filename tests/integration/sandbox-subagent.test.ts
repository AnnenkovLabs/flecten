import { afterEach, beforeEach, expect, test } from "bun:test";
import { existsSync } from "node:fs";
import { mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { sandboxHandlers } from "../../src/app/sandbox-handlers";
import type { AppService } from "../../src/app/service";
import { subagentChildRunner } from "../../src/app/subagent-child";
import { noteSandbox, wantsIsolation } from "../../src/app/subagent-sandbox";
import { defaultConfig } from "../../src/config/defaults";
import { exploreSubagent, implementSubagent } from "../../src/core/subagents/builtin";
import {
  genericSubagentResultSchema,
  loadSubagentDefinitions,
} from "../../src/core/subagents/definitions";
import type { SubagentSpec } from "../../src/core/subagents/types";
import type { ModelEvent } from "../../src/providers/types";
import { SandboxManager } from "../../src/sandbox/manager";
import { CheckpointStore } from "../../src/store/checkpoints";
import { builtinTools } from "../../src/tools/builtin";
import { ToolRegistry } from "../../src/tools/registry";
import { scriptedProvider } from "../helpers/fake-provider";
import { git, tempProject } from "../helpers/review";
import { sandboxRepo } from "../helpers/sandbox";

const dirs: string[] = [];
let home = "";
let savedHome: string | undefined;

beforeEach(async () => {
  home = await mkdtemp(join(tmpdir(), "flecten-sandbox-home-"));
  dirs.push(home);
  savedHome = process.env.FLECTEN_SANDBOX_HOME;
  process.env.FLECTEN_SANDBOX_HOME = home;
});

afterEach(async () => {
  if (savedHome === undefined) delete process.env.FLECTEN_SANDBOX_HOME;
  else process.env.FLECTEN_SANDBOX_HOME = savedHome;
  await Promise.all(dirs.splice(0).map((dir) => rm(dir, { recursive: true, force: true })));
});

const builder: SubagentSpec = {
  ...implementSubagent,
  id: "builder",
  name: "Builder",
  resultSchema: genericSubagentResultSchema,
  isolation: "worktree",
};

function runner(cwd: string, scripts: ModelEvent[][]) {
  const config = defaultConfig();
  const provider = scriptedProvider(scripts);
  const tools = new ToolRegistry(builtinTools(), { limits: config.tools });
  const run = subagentChildRunner({
    cwd,
    config: () => config,
    provider: () => provider,
    tools: () => tools,
    trusted: () => false,
    checkpoints: new CheckpointStore({ cwd }),
    shellCheckpoints: () => undefined,
    sandbox: () => undefined,
    osSandbox: () => undefined,
  });
  return {
    provider,
    run: () =>
      run({
        spec: builder,
        systemPrompt: builder.systemPrompt,
        messages: [{ role: "user", content: "Write notes.txt and report." }],
        allowedTools: builder.allowedTools,
        permissions: builder.permissions,
        budget: builder.budget,
        signal: new AbortController().signal,
      }),
  };
}

const report = (summary: string): ModelEvent[] => [
  { type: "text", delta: JSON.stringify({ summary }) },
  { type: "usage", input: 10, output: 4, cached: 0 },
  { type: "done", reason: "end" },
];

test("an isolated subagent works in its own worktree and reports where its work is", async () => {
  const repo = await sandboxRepo({ "README.md": "hello\n" });
  dirs.push(repo);
  const { provider, run } = runner(repo, [
    [
      {
        type: "tool_call",
        id: "write-1",
        name: "write",
        args: { path: "notes.txt", content: "from the subagent\n" },
      },
      { type: "usage", input: 10, output: 4, cached: 0 },
      { type: "done", reason: "tool_use" },
    ],
    report("Wrote notes."),
  ]);

  const result = await run();

  expect(result.error).toBeUndefined();
  const summary = (JSON.parse(result.text) as { summary: string }).summary;
  expect(summary.startsWith("Wrote notes.\n\nSandbox sb_")).toBe(true);
  expect(summary).toContain("1 file(s) changed (+1 -0), 1 commit(s)");
  expect(summary).toContain("git merge --squash flecten/sb_");
  // The checkout the user works in is untouched.
  expect(existsSync(join(repo, "notes.txt"))).toBe(false);
  expect(git(repo, ["status", "--porcelain"])).toBe("");
  const [sandbox] = await new SandboxManager({ project: repo }).list();
  expect(sandbox).toMatchObject({
    state: "finished",
    owner: { kind: "subagent", label: "Builder" },
    status: { dirty: 0, commits: 1, files: 1 },
  });
  expect(sandbox?.path.startsWith(join(home, "worktrees"))).toBe(true);
  expect(await readFile(join(sandbox?.path ?? "", "notes.txt"), "utf8")).toBe(
    "from the subagent\n",
  );
  // The child was told where it works, and its checkpoints live in the worktree.
  expect(JSON.stringify(provider.requests[0])).toContain("isolated git worktree of the project");
  expect(existsSync(join(sandbox?.path ?? "", ".flecten", "checkpoints"))).toBe(true);
  expect(existsSync(join(repo, ".flecten", "checkpoints"))).toBe(false);

  // A client sees the sandbox, brings the work in and removes it.
  const handlers = sandboxHandlers({ info: () => ({ cwd: repo }) } as unknown as AppService);
  const id = sandbox?.id ?? "";
  const listed = (await handlers["sandboxes.list"]({ type: "sandboxes.list" })) as {
    sandboxes: { id: string }[];
  };
  expect(listed.sandboxes.map((entry) => entry.id)).toEqual([id]);
  expect(await handlers["sandboxes.apply"]({ type: "sandboxes.apply", id })).toEqual({
    apply: { applied: true, files: 1 },
  });
  expect(await readFile(join(repo, "notes.txt"), "utf8")).toBe("from the subagent\n");
  expect(await handlers["sandboxes.remove"]({ type: "sandboxes.remove", id })).toEqual({
    removed: true,
  });
  expect(existsSync(sandbox?.path ?? "")).toBe(false);
  expect(() => handlers["sandboxes.remove"]({ type: "sandboxes.remove" })).toThrow();
});

test("an isolated subagent that changes nothing leaves no sandbox", async () => {
  const repo = await sandboxRepo({ "README.md": "hello\n" });
  dirs.push(repo);
  const { run } = runner(repo, [report("Nothing to change.")]);

  const result = await run();

  expect(JSON.parse(result.text)).toEqual({ summary: "Nothing to change." });
  expect(await new SandboxManager({ project: repo }).list()).toEqual([]);
  expect(git(repo, ["branch", "--list", "flecten/*"])).toBe("");
});

test("without a repository an isolated subagent fails with the reason and calls no model", async () => {
  const plain = await tempProject({ "a.txt": "a\n" });
  dirs.push(plain);
  const { provider, run } = runner(plain, [report("unused")]);

  const result = await run();

  expect(result.error).toContain("not inside a git repository");
  expect(provider.requests).toHaveLength(0);
});

test("isolation comes from the definition or from the project setting for writing subagents", async () => {
  const config = defaultConfig();
  const everywhere = { ...config, sandboxes: { subagents: true } };

  expect(wantsIsolation(implementSubagent, config)).toBe(false);
  expect(wantsIsolation(builder, config)).toBe(true);
  expect(wantsIsolation(implementSubagent, everywhere)).toBe(true);
  // A subagent that cannot write has nothing to isolate.
  expect(wantsIsolation(exploreSubagent, everywhere)).toBe(false);

  const agents = await mkdtemp(join(tmpdir(), "flecten-agents-"));
  dirs.push(agents);
  const definition = (isolation: string) =>
    [
      "---",
      "name: builder",
      "description: Builds what is asked",
      "allowed-tools: [read, write]",
      "permissions:",
      "  - action: write",
      "    policy: allow",
      "budget:",
      "  maxTurns: 5",
      "  maxTokens: 1000",
      `isolation: ${isolation}`,
      "---",
      "Build what is asked.",
    ].join("\n");
  await writeFile(join(agents, "builder.md"), definition("worktree"));
  expect(loadSubagentDefinitions([agents])[0]?.isolation).toBe("worktree");
  await writeFile(join(agents, "builder.md"), definition("container"));
  expect(() => loadSubagentDefinitions([agents])).toThrow("isolation");
});

test("the sandbox note extends a report without breaking it", () => {
  const usage = { input: 0, output: 0, cached: 0 };
  const plain = { text: '{"summary":"Done.","files":["a.ts"]}', usage };

  expect(noteSandbox(plain, undefined)).toBe(plain);
  expect(JSON.parse(noteSandbox(plain, "Sandbox sb_1.").text)).toEqual({
    summary: "Done.\n\nSandbox sb_1.",
    files: ["a.ts"],
  });
  expect(noteSandbox({ text: "half an answer", usage }, "Sandbox sb_1.").text).toBe(
    "half an answer\n\nSandbox sb_1.",
  );
  expect(noteSandbox({ text: "", usage }, "Sandbox sb_1.").text).toBe("Sandbox sb_1.");
});
