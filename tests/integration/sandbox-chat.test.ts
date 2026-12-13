import { afterEach, beforeEach, expect, test } from "bun:test";
import { existsSync } from "node:fs";
import { mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { sandboxHandlers } from "../../src/app/sandbox-handlers";
import { chatSandboxScope } from "../../src/app/sandbox-session";
import type { AppService } from "../../src/app/service";
import { subagentChildRunner } from "../../src/app/subagent-child";
import { defaultConfig } from "../../src/config/defaults";
import type { SessionOptions } from "../../src/core/session/options";
import { sessionToolOptions } from "../../src/core/session/tool-options";
import { implementSubagent } from "../../src/core/subagents/builtin";
import { genericSubagentResultSchema } from "../../src/core/subagents/definitions";
import { createSubagentRuntime } from "../../src/core/subagents/factory";
import type { SubagentChildRequest, SubagentSpec } from "../../src/core/subagents/types";
import type { ModelEvent } from "../../src/providers/types";
import { SandboxPolicy } from "../../src/security/sandbox";
import { CheckpointStore } from "../../src/store/checkpoints";
import { builtinTools } from "../../src/tools/builtin";
import { ToolRegistry } from "../../src/tools/registry";
import type { ToolContext } from "../../src/tools/types";
import { scriptedProvider } from "../helpers/fake-provider";
import { git, tempProject, tempRepo } from "../helpers/review";

const dirs: string[] = [];
const saved: Record<string, string | undefined> = {};

beforeEach(async () => {
  const home = await mkdtemp(join(tmpdir(), "flecten-sandbox-home-"));
  dirs.push(home);
  for (const name of ["FLECTEN_SANDBOX_HOME", "FLECTEN_CONFIG"]) saved[name] = process.env[name];
  process.env.FLECTEN_SANDBOX_HOME = home;
  process.env.FLECTEN_CONFIG = join(home, "config.json");
  await writeFile(process.env.FLECTEN_CONFIG, "{}\n");
});

afterEach(async () => {
  for (const [name, value] of Object.entries(saved)) {
    if (value === undefined) delete process.env[name];
    else process.env[name] = value;
  }
  await Promise.all(dirs.splice(0).map((dir) => rm(dir, { recursive: true, force: true })));
});

async function repository(): Promise<string> {
  const repo = await tempRepo({ "README.md": "hello\n" });
  dirs.push(repo);
  return repo;
}

function handlers(cwd: string) {
  return sandboxHandlers({
    info: () => ({ cwd, trustAccepted: false }),
  } as unknown as AppService);
}

test("a client creates a sandbox for a new chat, and the chat is bound to its worktree", async () => {
  const repo = await repository();
  const config = defaultConfig();

  const made = (await handlers(repo)["sandboxes.create"]({
    type: "sandboxes.create",
    label: "Fix pagination",
  })) as { sessionId: string; sandbox: { id: string; path: string; port: number; branch: string } };

  expect(made.sessionId.startsWith("s_")).toBe(true);
  expect(git(made.sandbox.path, ["rev-parse", "--abbrev-ref", "HEAD"])).toBe(made.sandbox.branch);
  const scope = await chatSandboxScope({ cwd: repo, sessionId: made.sessionId }, config);
  expect(scope?.cwd).toBe(made.sandbox.path);
  expect(scope?.env).toMatchObject({
    PORT: String(made.sandbox.port),
    FLECTEN_PORT: String(made.sandbox.port),
    FLECTEN_SANDBOX: made.sandbox.id,
  });
  // Checkpoints of the chat are kept inside its worktree, apart from the checkout.
  expect(scope?.checkpoints?.cwd).toBe(made.sandbox.path);
  expect(scope?.security?.()).toEqual({ sandbox: scope?.sandbox, osSandbox: scope?.osSandbox });
  // The same binding serves every reconfiguration of the chat.
  expect(await chatSandboxScope({ cwd: repo, sessionId: made.sessionId }, config)).toBe(scope);

  // Other chats, and a chat whose worktree is gone, work in the checkout.
  expect(await chatSandboxScope({ cwd: repo, sessionId: "s_other" }, config)).toBeUndefined();
  expect(await chatSandboxScope({ cwd: repo }, config)).toBeUndefined();
  await scope?.shellCheckpoints?.ready();
  await rm(made.sandbox.path, { recursive: true, force: true });
  expect(await chatSandboxScope({ cwd: repo, sessionId: made.sessionId }, config)).toBeUndefined();
});

test("removing a newly bound chat waits for snapshot indexing to release its worktree", async () => {
  const repo = await repository();
  const config = defaultConfig();
  const control = handlers(repo);
  const made = (await control["sandboxes.create"]({ type: "sandboxes.create" })) as {
    sessionId: string;
    sandbox: { id: string; path: string };
  };
  const scope = await chatSandboxScope({ cwd: repo, sessionId: made.sessionId }, config);
  expect(scope?.shellCheckpoints).toBeDefined();
  await control["sandboxes.remove"]({ type: "sandboxes.remove", id: made.sandbox.id });
  expect(existsSync(made.sandbox.path)).toBe(false);
  expect(await chatSandboxScope({ cwd: repo, sessionId: made.sessionId }, config)).toBeUndefined();
});

test("a base that is not a commit is refused and leaves nothing behind", async () => {
  const repo = await repository();
  let message = "";

  try {
    await handlers(repo)["sandboxes.create"]({ type: "sandboxes.create", base: "--force" });
  } catch (error) {
    message = error instanceof Error ? error.message : String(error);
  }

  expect(message).toContain("is not a commit");
  expect(git(repo, ["branch", "--list", "flecten/*"])).toBe("");
});

test("commands of a session get its variables on top of the environment it may see", async () => {
  const cwd = await tempProject();
  dirs.push(cwd);
  const base = {
    cwd,
    logDir: () => join(cwd, "logs"),
    limits: defaultConfig().tools,
    model: "gpt-5.1",
    providerId: "openai",
  } as unknown as SessionOptions;
  const policy = new SandboxPolicy({
    workspaceRoot: cwd,
    allowNetwork: false,
    readDenyPrefixes: [],
    writeDenyPrefixes: [],
    envAllowlist: ["PATH"],
  });

  const plain = sessionToolOptions(base, "s_1");
  const withPort = sessionToolOptions({ ...base, env: { PORT: "4010" } }, "s_1");
  const allowlisted = sessionToolOptions(
    { ...base, sandbox: policy, env: { PORT: "4010" } },
    "s_1",
  );

  expect("env" in plain).toBe(false);
  expect(withPort.env?.PORT).toBe("4010");
  expect(withPort.env?.PATH).toBe(process.env.PATH);
  expect(Object.keys(allowlisted.env ?? {}).sort()).toEqual(["PATH", "PORT"]);
});

const builder: SubagentSpec = {
  ...implementSubagent,
  id: "builder",
  name: "Builder",
  resultSchema: genericSubagentResultSchema,
};

const writeThenReport: ModelEvent[][] = [
  [
    {
      type: "tool_call",
      id: "write-1",
      name: "write",
      args: { path: "notes.txt", content: "from the child\n" },
    },
    { type: "usage", input: 10, output: 4, cached: 0 },
    { type: "done", reason: "tool_use" },
  ],
  [
    { type: "text", delta: JSON.stringify({ summary: "Wrote notes." }) },
    { type: "usage", input: 10, output: 4, cached: 0 },
    { type: "done", reason: "end" },
  ],
];

test("a subagent of a session that works elsewhere works in the same folder", async () => {
  const project = await tempProject({ "README.md": "project\n" });
  const elsewhere = await tempProject({ "README.md": "sandbox\n" });
  dirs.push(project, elsewhere);
  const config = defaultConfig();
  const tools = new ToolRegistry(builtinTools(), { limits: config.tools });
  const provider = scriptedProvider(writeThenReport);
  const captured: SubagentChildRequest[] = [];
  const run = subagentChildRunner({
    cwd: project,
    config: () => config,
    provider: () => provider,
    tools: () => tools,
    trusted: () => false,
    checkpoints: new CheckpointStore({ cwd: project }),
    shellCheckpoints: () => undefined,
    sandbox: () => undefined,
    osSandbox: () => undefined,
  });
  const runtime = createSubagentRuntime({
    specs: [builder],
    runChild: (request) => {
      captured.push(request);
      return run(request);
    },
  });
  const parent = {
    cwd: elsewhere,
    sessionId: "s_parent",
    signal: new AbortController().signal,
    checkpoints: new CheckpointStore({ cwd: elsewhere }),
    env: { PORT: "4010" },
  } as unknown as ToolContext;

  const invocation = runtime.factory(parent);
  const result = await invocation.runner.run("builder", "Write notes.txt", {
    runChild: invocation.runChild,
  });

  expect(result.error).toBeUndefined();
  expect(captured[0]?.parentFolder).toMatchObject({ cwd: elsewhere, env: { PORT: "4010" } });
  expect(await readFile(join(elsewhere, "notes.txt"), "utf8")).toBe("from the child\n");
  expect(existsSync(join(project, "notes.txt"))).toBe(false);
  expect(existsSync(join(elsewhere, ".flecten", "checkpoints"))).toBe(true);
});
