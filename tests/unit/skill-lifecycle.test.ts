import { afterEach, expect, test } from "bun:test";
import { mkdir, mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { createAppService } from "../../src/app/service";
import { defaultConfig } from "../../src/config/defaults";
import { ProviderConfigSchema } from "../../src/config/schema";
import type { Event, RunResult } from "../../src/core/types";
import { replaySkillActivations } from "../../src/skills/replay";
import type { SkillActivations } from "../../src/skills/tool";

const dirs: string[] = [];
const servers: Array<ReturnType<typeof Bun.serve>> = [];
afterEach(async () => {
  for (const server of servers.splice(0)) server.stop(true);
  await Promise.all(dirs.splice(0).map((dir) => rm(dir, { recursive: true, force: true })));
});
function streamed(content: unknown) {
  return new Response(`data: ${JSON.stringify(content)}\n\ndata: [DONE]\n\n`, {
    headers: { "content-type": "text/event-stream" },
  });
}
function calls(items: Array<{ name: string; args: unknown }>) {
  return streamed({
    choices: [
      {
        delta: {
          tool_calls: items.map(({ name, args }, index) => ({
            index,
            id: `call-${index}`,
            type: "function",
            function: { name, arguments: JSON.stringify(args) },
          })),
        },
        finish_reason: "tool_calls",
      },
    ],
  });
}

test("a real parallel model batch installs skill restrictions before shell execution and preserves them across reload", async () => {
  const cwd = await mkdtemp(join(tmpdir(), "flecten-skill-lifecycle-"));
  dirs.push(cwd);
  const directory = join(cwd, ".flecten/skills/reader");
  await mkdir(directory, { recursive: true });
  await Bun.write(
    join(directory, "SKILL.md"),
    "---\nname: reader\ndescription: Read source\nallowed-tools: read grep\n---\nRead files only.",
  );
  let turn = 0;
  let scenario: "activate" | "continue" | "untrusted" = "activate";
  const server = Bun.serve({
    port: 0,
    async fetch(request) {
      await request.json();
      turn += 1;
      if (turn % 2 === 0)
        return streamed({
          choices: [{ delta: { content: "<summary>Finished.</summary>" }, finish_reason: "stop" }],
        });
      if (scenario === "activate")
        return calls([
          { name: "skill", args: { name: "reader" } },
          { name: "bash", args: { command: "touch forbidden" } },
        ]);
      if (scenario === "continue")
        return calls([{ name: "bash", args: { command: "touch forbidden" } }]);
      return calls([{ name: "skill", args: { name: "reader" } }]);
    },
  });
  servers.push(server);
  const config = defaultConfig();
  config.conversation = { enabled: false };
  config.provider = "local";
  config.model = "test";
  config.providers = {
    local: ProviderConfigSchema.parse({
      protocol: "openai-chat",
      baseUrl: server.url.href,
      models: { test: { context: 65536, output: 1024, tools: true, reasoning: false } },
    }),
  };
  config.skills = {
    sources: ["project-flecten"],
    builtin: false,
    scout: { enabled: false },
  };
  config.catalog.autoRefresh = false;
  config.loop.parallelTools = true;
  config.sandbox = { ...config.sandbox, enabled: false } as typeof config.sandbox;
  config.permissions = { ...config.permissions, shell: "allow" } as typeof config.permissions;
  await Bun.write(join(cwd, "flecten.config.json"), JSON.stringify(config));
  const first = await createAppService(cwd);
  let sessionId = "";
  try {
    await first.acceptTrust();
    const events: Event[] = [];
    first.session.subscribe((event) => events.push(event));
    const result = (await first.session.send({
      type: "run",
      prompt: "Use the reader skill",
    })) as RunResult;
    sessionId = result.sessionId;
    expect(events.filter((event) => event.type === "error")).toEqual([]);
    const finished = events.filter((event) => event.type === "tool.finished");
    expect(finished[0]).toMatchObject({ call: { name: "skill" }, result: { ok: true } });
    expect(finished[1]).toMatchObject({
      call: { name: "bash" },
      result: { ok: false, data: { kind: "permission" } },
    });
    expect(await Bun.file(join(cwd, "forbidden")).exists()).toBe(false);
    const draft = first.settings().config;
    draft.skills = {
      ...draft.skills,
      sources: ["project-flecten"],
      trust: { reader: "untrusted" },
    };
    await first.saveSettings({ config: draft });
    expect(await first.extensions.skills()).toMatchObject([{ name: "reader", trust: "untrusted" }]);
  } finally {
    await first.dispose();
  }

  const reopened = await createAppService(cwd);
  try {
    await reopened.acceptTrust();
    expect(reopened.settings().config.skills?.trust?.reader).toBe("untrusted");
    const events: Event[] = [];
    reopened.session.subscribe((event) => events.push(event));
    scenario = "continue";
    turn = 0;
    await reopened.session.send({ type: "run", sessionId, prompt: "Continue" });
    expect(
      events.find((event) => event.type === "tool.finished" && event.call.name === "bash"),
    ).toMatchObject({ result: { ok: false, data: { kind: "permission" } } });
    expect(await Bun.file(join(cwd, "forbidden")).exists()).toBe(false);
    scenario = "untrusted";
    turn = 0;
    events.length = 0;
    await reopened.session.send({ type: "run", prompt: "Use reader" });
    expect(events.find((event) => event.type === "tool.finished")).toMatchObject({
      call: { name: "skill" },
      result: { ok: false, output: "", data: { kind: "permission" } },
    });
  } finally {
    await reopened.dispose();
  }
});

test("deactivating a skill takes effect in the same batch and survives session reload", async () => {
  const cwd = await mkdtemp(join(tmpdir(), "flecten-skill-deactivate-"));
  dirs.push(cwd);
  const directory = join(cwd, ".flecten/skills/reader");
  await mkdir(directory, { recursive: true });
  await Bun.write(
    join(directory, "SKILL.md"),
    "---\nname: reader\ndescription: Read source\nallowed-tools: read grep\n---\nRead files only.",
  );
  let turn = 0;
  let scenario: "activate" | "deactivate-and-run" | "after-reload" = "activate";
  const server = Bun.serve({
    port: 0,
    async fetch(request) {
      await request.json();
      turn += 1;
      if (turn % 2 === 0)
        return streamed({
          choices: [{ delta: { content: "<summary>Finished.</summary>" }, finish_reason: "stop" }],
        });
      if (scenario === "activate") return calls([{ name: "skill", args: { name: "reader" } }]);
      if (scenario === "deactivate-and-run")
        return calls([
          { name: "skill", args: { name: "reader", action: "deactivate" } },
          { name: "bash", args: { command: "touch unlocked" } },
        ]);
      return calls([{ name: "bash", args: { command: "touch after-reload" } }]);
    },
  });
  servers.push(server);
  const config = defaultConfig();
  config.conversation = { enabled: false };
  config.provider = "local";
  config.model = "test";
  config.providers = {
    local: ProviderConfigSchema.parse({
      protocol: "openai-chat",
      baseUrl: server.url.href,
      models: { test: { context: 65536, output: 1024, tools: true, reasoning: false } },
    }),
  };
  config.skills = {
    sources: ["project-flecten"],
    builtin: false,
    scout: { enabled: false },
  };
  config.catalog.autoRefresh = false;
  config.loop.parallelTools = true;
  config.sandbox = { ...config.sandbox, enabled: false } as typeof config.sandbox;
  config.permissions = { ...config.permissions, shell: "allow" } as typeof config.permissions;
  await Bun.write(join(cwd, "flecten.config.json"), JSON.stringify(config));

  const first = await createAppService(cwd);
  let sessionId = "";
  try {
    await first.acceptTrust();
    const firstRun = (await first.session.send({
      type: "run",
      prompt: "Activate reader",
    })) as RunResult;
    sessionId = firstRun.sessionId;
    scenario = "deactivate-and-run";
    turn = 0;
    const events: Event[] = [];
    first.session.subscribe((event) => events.push(event));
    await first.session.send({ type: "run", sessionId, prompt: "Finish reader and run shell" });
    const finished = events.filter((event) => event.type === "tool.finished");
    expect(finished[0]).toMatchObject({ call: { name: "skill" }, result: { ok: true } });
    expect(finished[1]).toMatchObject({ call: { name: "bash" }, result: { ok: true } });
    expect(await Bun.file(join(cwd, "unlocked")).exists()).toBe(true);
  } finally {
    await first.dispose();
  }

  const reopened = await createAppService(cwd);
  try {
    await reopened.acceptTrust();
    scenario = "after-reload";
    turn = 0;
    const events: Event[] = [];
    reopened.session.subscribe((event) => events.push(event));
    await reopened.session.send({ type: "run", sessionId, prompt: "Run shell after reload" });
    expect(
      events.find((event) => event.type === "tool.finished" && event.call.name === "bash"),
    ).toMatchObject({ result: { ok: true } });
    expect(await Bun.file(join(cwd, "after-reload")).exists()).toBe(true);
  } finally {
    await reopened.dispose();
  }
});

test("replaySkillActivations replays single and all deactivations deterministically", () => {
  const sid = "s_replay";
  const activate = (name: string, allowedTools: string[]): Event => ({
    type: "tool.finished",
    sessionId: sid,
    call: { id: `act-${name}`, name: "skill", args: { name } },
    result: {
      ok: true,
      output: name,
      data: {
        kind: "skill",
        name,
        directory: "/tmp",
        resources: [],
        trust: "trusted",
        allowedTools,
        reused: false,
      },
    },
  });
  const deactivate = (names: string[], all: boolean): Event => ({
    type: "tool.finished",
    sessionId: sid,
    call: { id: "deact", name: "skill", args: { action: "deactivate" } },
    result: { ok: true, output: "deactivated", data: { kind: "skill-deactivate", names, all } },
  });

  const activations: SkillActivations = new Map();
  replaySkillActivations(
    sid,
    [activate("a", ["read"]), activate("b", ["bash"]), deactivate(["a"], false)],
    activations,
  );
  expect([...(activations.get(sid)?.keys() ?? [])]).toEqual(["b"]);

  const cleared: SkillActivations = new Map();
  replaySkillActivations(
    sid,
    [activate("a", ["read"]), activate("b", ["bash"]), deactivate(["a", "b"], true)],
    cleared,
  );
  expect(cleared.has(sid)).toBe(false);
});

test("deactivating an untrusted active skill still succeeds and clears the block", async () => {
  const cwd = await mkdtemp(join(tmpdir(), "flecten-skill-untrusted-deact-"));
  dirs.push(cwd);
  const directory = join(cwd, ".flecten/skills/reader");
  await mkdir(directory, { recursive: true });
  await Bun.write(
    join(directory, "SKILL.md"),
    "---\nname: reader\ndescription: Read source\nallowed-tools: read\n---\nRead only.",
  );
  const { discoverSkills } = await import("../../src/skills/discover");
  const { createSkillTool } = await import("../../src/skills/tool");
  const { skillToolPolicy } = await import("../../src/skills/policy");
  const { builtinTools } = await import("../../src/tools/builtin");
  const { ToolRegistry } = await import("../../src/tools/registry");
  const { ReadTracker } = await import("../../src/tools/util/read-tracker");
  const limits = {
    maxOutputBytes: 50_000,
    maxOutputLines: 2000,
    bashTimeoutMs: 10_000,
    readLimitLines: 2000,
  };
  const ctx = {
    sessionId: "s_untrust",
    cwd,
    signal: new AbortController().signal,
    logDir: join(cwd, ".flecten/logs"),
    limits,
    reads: new ReadTracker(),
  };
  let discovery = await discoverSkills(cwd, { sources: ["project-flecten"], builtin: false });
  const activations: SkillActivations = new Map();
  const makeRegistry = () => {
    const tool = createSkillTool(discovery.skills, activations);
    if (!tool) throw new Error("expected skill tool");
    return new ToolRegistry([...builtinTools(), tool], {
      limits,
      authorize: skillToolPolicy(activations, () => discovery),
    });
  };

  await makeRegistry().run({ id: "a1", name: "skill", args: { name: "reader" } }, ctx);
  discovery = await discoverSkills(cwd, {
    sources: ["project-flecten"],
    builtin: false,
    trust: { reader: "untrusted" },
  });
  const blocked = await makeRegistry().run(
    { id: "b1", name: "bash", args: { command: "printf hi" } },
    ctx,
  );
  expect(blocked.ok).toBe(false);
  expect(blocked.error).toContain("no longer trusted");

  const deactivated = await makeRegistry().run(
    { id: "d1", name: "skill", args: { name: "reader", action: "deactivate" } },
    ctx,
  );
  expect(deactivated.ok).toBe(true);
  expect(
    (await makeRegistry().run({ id: "b2", name: "bash", args: { command: "printf ok" } }, ctx)).ok,
  ).toBe(true);
});
