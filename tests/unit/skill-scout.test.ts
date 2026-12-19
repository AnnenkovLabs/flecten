import { afterEach, expect, test } from "bun:test";
import { mkdir, mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { SkillScout, type SkillScoutDeps } from "../../src/app/skill-scout";
import type { Event, Message } from "../../src/core/types";
import type { ModelEvent, ModelProvider, ModelRequest } from "../../src/providers/types";
import { discoverSkills } from "../../src/skills/discover";
import { replaySkillActivations } from "../../src/skills/replay";
import type { SkillActivations } from "../../src/skills/tool";

const cleanup: Array<() => unknown> = [];
afterEach(async () => {
  for (const step of cleanup.splice(0).reverse()) await step();
});

const pick = (...names: string[]) =>
  JSON.stringify({
    candidates: names.map((skill) => ({ skill, reason: `needs ${skill}`, apply: true })),
  });

async function setup(
  answers: Array<string | ((signal: AbortSignal) => Promise<string>)>,
  overrides: Partial<SkillScoutDeps> = {},
) {
  const cwd = await mkdtemp(join(tmpdir(), "flecten-scout-"));
  cleanup.push(() => rm(cwd, { recursive: true, force: true }));
  for (const [name, body] of [
    ["deploy", "Deploy body."],
    ["tests", "Tests body."],
    ["huge", "word ".repeat(20_000)],
  ] as const) {
    await mkdir(join(cwd, ".flecten/skills", name), { recursive: true });
    await Bun.write(
      join(cwd, ".flecten/skills", name, "SKILL.md"),
      `---\nname: ${name}\ndescription: About ${name}\n---\n${body}`,
    );
  }
  const { skills } = await discoverSkills(cwd, { home: cwd, sources: ["project-flecten"] });
  const requests: ModelRequest[] = [];
  const provider: ModelProvider = {
    id: "fake",
    model: "fake",
    async *stream(request, signal): AsyncGenerator<ModelEvent> {
      requests.push(structuredClone(request));
      const answer = answers[requests.length - 1] ?? pick();
      const text = typeof answer === "string" ? answer : await answer(signal);
      yield { type: "text", delta: text };
      yield { type: "usage", input: 10, output: 2, cached: 8 };
      yield { type: "done", reason: "end" };
    },
  };
  const activations: SkillActivations = new Map();
  const charged: string[] = [];
  const scout = new SkillScout({
    enabled: () => true,
    skills: () => skills,
    cards: async () =>
      new Map([
        [
          "deploy",
          { situations: ["выкатить релиз"], changes: "Adds a canary.", notFor: [], closest: [] },
        ],
      ]),
    activations,
    target: () => ({ provider, providerId: "fake", model: "fake", maxOutputTokens: 4000 }),
    permitted: () => true,
    events: async () => [],
    account: (sessionId) => charged.push(sessionId),
    secrets: () => [],
    ...overrides,
  });
  cleanup.push(() => scout.dispose());
  return { scout, requests, activations, charged };
}

const message = (
  prompt: string,
  extra: Partial<Extract<Event, { type: "session.started" }>> = {},
) =>
  ({
    type: "session.started",
    sessionId: "s",
    provider: "fake",
    model: "fake",
    prompt,
    ...extra,
  }) as Event;

async function delivered(scout: SkillScout, id = "s", history: Message[] = [], tokens = 2000) {
  for (let attempt = 0; attempt < 100; attempt++) {
    const delivery = await scout.beforeTurn(id, history, tokens);
    if (delivery) return delivery;
    await Bun.sleep(5);
  }
  return undefined;
}

test("delivers a chosen skill once and restores it when compaction removed the message", async () => {
  const h = await setup([pick("deploy", "unknown")]);
  h.scout.note(message("ship it"));
  const delivery = await delivered(h.scout);
  expect(delivery?.references.map((reference) => reference.name)).toEqual(["deploy"]);
  expect(delivery?.text).toContain("Deploy body.");
  expect(delivery?.text).toContain("needs deploy");
  expect(h.requests[0]?.system).toContain("выкатить релиз");
  expect(h.requests[0]?.tools).toEqual([]);
  expect(h.requests[0]?.toolChoice).toBeUndefined();
  expect(h.charged).toEqual(["s"]);
  if (!delivery) throw new Error("missing delivery");

  const history: Message[] = [
    { role: "user", content: delivery.text, skillReferences: delivery.references },
  ];
  expect(await h.scout.beforeTurn("s", history, 2000)).toBeUndefined();
  expect((await h.scout.beforeTurn("s", [], 2000))?.text).toContain("Deploy body.");
  h.activations.delete("s");
  expect(await h.scout.beforeTurn("s", [], 2000)).toBeUndefined();

  const replayed: SkillActivations = new Map();
  replaySkillActivations(
    "s",
    [{ type: "notice.applied", sessionId: "s", text: "", skillReferences: delivery.references }],
    replayed,
  );
  expect(replayed.get("s")?.get("deploy")).toMatchObject({
    delivered: true,
    data: { allowedTools: [] },
  });
});

test("a skill that does not fit is named instead of being cut", async () => {
  const h = await setup([pick("huge", "tests")]);
  h.scout.note(message("test it"));
  const delivery = await delivered(h.scout);
  expect(delivery?.references.map((reference) => reference.name)).toEqual(["tests"]);
  expect(delivery?.text).toContain("- `huge`: needs huge");
  expect(delivery?.text).not.toContain("word word");
});

test("a newer message replaces the choice in progress and sees the earlier conversation", async () => {
  let cancelled = false;
  const h = await setup([
    (signal) =>
      new Promise((_resolve, reject) => {
        signal.addEventListener("abort", () => {
          cancelled = true;
          reject(signal.reason);
        });
      }),
    pick("tests"),
  ]);
  h.scout.note(message("deploy the service", { role: "talker" }));
  await Bun.sleep(5);
  h.scout.note({
    type: "message.finished",
    sessionId: "s",
    text: "Should I write tests first?",
    reasoning: "",
    toolCalls: [],
  });
  h.scout.note(message("yes", { role: "talker" }));
  const delivery = await delivered(h.scout, "s_worker");
  expect(cancelled).toBe(true);
  expect(delivery?.references.map((reference) => reference.name)).toEqual(["tests"]);
  const situation = JSON.stringify(h.requests[1]?.messages);
  expect(situation).toContain("deploy the service");
  expect(situation).toContain("Should I write tests first?");
  expect(await h.scout.beforeTurn("s", [], 2000)).toBeUndefined();
});

test("repairs one malformed answer, then gives up without disturbing the agent", async () => {
  const repaired = await setup(["not json", pick("tests")]);
  repaired.scout.note(message("test it"));
  expect((await delivered(repaired.scout))?.references).toHaveLength(1);
  expect(repaired.requests).toHaveLength(2);

  const broken = await setup(["not json", "still not json", pick("tests")]);
  broken.scout.note(message("test it"));
  await Bun.sleep(30);
  expect(broken.requests).toHaveLength(2);
  expect(await broken.scout.beforeTurn("s", [], 2000)).toBeUndefined();
});

test("asks nothing for harness turns, when disabled, or when skills need approval", async () => {
  const internal = await setup([pick("tests")]);
  internal.scout.note(message("Worker finished", { internal: true }));
  internal.scout.note(message("Continue", { continuation: true }));
  const disabled = await setup([pick("tests")], { enabled: () => false });
  disabled.scout.note(message("test it"));
  const guarded = await setup([pick("tests")], { permitted: () => false });
  guarded.scout.note(message("test it"));
  await Bun.sleep(20);
  for (const h of [internal, disabled, guarded]) {
    expect(h.requests).toHaveLength(0);
    expect(await h.scout.beforeTurn("s", [], 2000)).toBeUndefined();
  }
});
