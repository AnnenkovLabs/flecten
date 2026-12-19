import { expect, test } from "bun:test";
import type { TwinDecision, TwinDelegateInput, TwinEpisode, TwinSnapshot } from "../../shared/twin";
import { SessionTwinDriver, type TwinRuntime } from "../../src/app/session-twin";
import { TwinWatch } from "../../src/app/twin-watch";
import { RunBudget } from "../../src/core/session/budget";
import type { Command, Event } from "../../src/core/types";
import type { ModelProvider } from "../../src/providers/types";
import { TwinInferenceError } from "../../src/twin/inference-error";
import { TwinStateStore } from "../../src/twin/state";

const snapshot = (entries: number): TwinSnapshot => ({
  enabled: true,
  sources: [],
  candidates: [],
  entries: Array.from({ length: entries }, (_, index) => ({
    id: `case-${index}`,
    kind: "lesson",
    layer: "case",
    reaction: "calm",
    strength: 1,
    voice: "",
    summary: "Shorter",
    content: "Made it shorter",
    appliesWhen: "Reports",
    before: "",
    after: "",
    basis: [],
    evidence: [
      { sourceId: "flecten", sessionId: "s", reference: "r", quote: "короче", digest: "d" },
    ],
    revision: 1,
    updatedAt: "2026-01-01T00:00:00.000Z",
  })),
  training: {
    state: "idle",
    message: "",
    sessions: 0,
    messages: 0,
    usage: { input: 0, output: 0, cached: 0 },
    provider: "",
    model: "",
  },
  limits: { maxCandidates: 12, maxProfileEntries: 1000 },
});

const decision = (fields: Partial<TwinDecision> = {}): TwinDecision => ({
  verdict: "pass",
  voice: "",
  instructions: "",
  entryIds: [],
  areas: [],
  emotion: "calm",
  usage: { input: 1, output: 1, cached: 0 },
  provider: "test",
  model: "test",
  ...fields,
});

function watch(delegate: TwinRuntime["delegate"], entries = 0) {
  const sent: Command[] = [];
  const emitted: Event[] = [];
  const episodes: TwinEpisode[] = [];
  const driver = new SessionTwinDriver({
    twin: {
      get: async () => snapshot(entries),
      delegate,
      observe: async (episode) => {
        episodes.push(episode);
        return undefined;
      },
    },
    sessionId: () => "chat",
    ledger: new RunBudget({}),
    emit: (event) => emitted.push(event),
    sendToChat: async (command) => void sent.push(command),
  });
  const say = (prompt: string) =>
    driver.note({
      type: "session.started",
      sessionId: "chat",
      provider: "test",
      model: "test",
      prompt,
    });
  const step = (path: string) =>
    driver.note({
      type: "tool.finished",
      sessionId: "chat",
      call: { id: path, name: "edit", args: { path } },
      result: { ok: true, output: "" },
    });
  const finish = () =>
    driver.note({
      type: "session.finished",
      sessionId: "chat",
      result: {
        sessionId: "chat",
        pass: true,
        stopReason: "done",
        summary: "Done",
        turns: 1,
        usage: { input: 1, output: 1, cached: 0 },
      },
    });
  return { driver, sent, emitted, episodes, say, step, finish };
}

async function until(predicate: () => boolean): Promise<void> {
  const deadline = Date.now() + 2000;
  while (!predicate()) {
    if (Date.now() > deadline) throw new Error("Timed out");
    await Bun.sleep(2);
  }
}

test("Twin speaks before the work starts, and only when it has cases to speak from", async () => {
  const looks: TwinDelegateInput[] = [];
  const delegate: TwinRuntime["delegate"] = async (input) => {
    looks.push(input);
    return decision({
      verdict: "revise",
      voice: "Сразу буллитами.",
      areas: [{ type: "тексты", subtype: "отчёты" }],
    });
  };
  const empty = watch(delegate);
  empty.say("напиши отчёт");
  await Bun.sleep(20);
  expect(looks).toHaveLength(0);

  const trained = watch(delegate, 1);
  trained.say("напиши отчёт");
  await until(() => trained.sent.length === 1);
  expect(looks[0]).toMatchObject({ phase: "prepare", chatId: "chat", task: "напиши отчёт" });
  expect(trained.sent[0]).toMatchObject({ type: "queue.add", mode: "steer", actor: "twin" });
  trained.finish();
  await until(() => looks.length === 2);
  // What the chat is about carries over to the next look.
  expect(looks[1]).toMatchObject({
    phase: "final",
    areas: [{ type: "тексты", subtype: "отчёты" }],
  });
});

test("A remark about work that moved on is checked again before it is sent", async () => {
  const looks: TwinDelegateInput[] = [];
  const first = Promise.withResolvers<TwinDecision>();
  const h = watch(async (input) => {
    looks.push(input);
    if (looks.length === 1) return first.promise;
    return decision();
  });
  h.say("сделай меню");
  for (let index = 0; index < 6; index += 1) h.step(`file-${index}`);
  await until(() => looks.length === 1);
  h.step("fixed-meanwhile");
  first.resolve(decision({ verdict: "revise", voice: "Отступы разные.", emotion: "angry" }));
  await until(() => looks.length === 2);
  expect(looks[1]?.directive).toContain("1 more step(s)");
  expect(looks[1]?.directive).toContain("Отступы разные.");
  expect(looks[1]?.since).toBeDefined();
  await until(() => !h.driver.isBusy());
  // It was fixed while Twin was looking, so nothing is said.
  expect(h.sent).toHaveLength(0);
});

test("Twin sets its own pace between looks", async () => {
  let looks = 0;
  const h = watch(async () => {
    looks += 1;
    return decision({ lookAgainAfter: looks === 1 ? 2 : 60 });
  });
  h.say("сделай меню");
  const steps = async (count: number) => {
    for (let index = 0; index < count; index += 1) h.step(`f-${index}`);
    await Bun.sleep(15);
  };
  await steps(5);
  expect(looks).toBe(0);
  await steps(1);
  expect(looks).toBe(1);
  await steps(2);
  expect(looks).toBe(2);
  await steps(30);
  expect(looks).toBe(2);
});

test("Every message is learned with its work, whatever its tone", async () => {
  const h = watch(async () => decision());
  h.say("сделай подсветку");
  h.step("led.ts");
  h.finish();
  h.say("чуть светлее");
  h.step("led.ts");
  h.finish();
  expect(h.episodes.map((episode) => episode.text)).toEqual(["сделай подсветку", "чуть светлее"]);
  expect(h.episodes[1]).toMatchObject({ before: "edit: path=led.ts" });
  expect(h.episodes[1]?.after).toContain("edit: path=led.ts");
});

test("A broken Twin model hands the question to the chat's own model", async () => {
  const failing: ModelProvider = {
    id: "broken",
    model: "broken",
    // biome-ignore lint/correctness/useYield: the provider fails before its first event.
    async *stream() {
      throw new Error("provider returned 502");
    },
  };
  const target = (provider: ModelProvider, id: string) => ({
    provider,
    providerId: id,
    model: id,
    price: () => 0,
  });
  const calls: string[] = [];
  const options = {
    cwd: process.cwd(),
    secrets: () => [],
    target: () => target(failing, "broken"),
  };
  const library = new TwinStateStore(process.cwd()).library.folder;
  const run = async ({ providerId }: { providerId: string }) => {
    calls.push(providerId);
    if (providerId === "broken") throw new TwinInferenceError("502", decision().usage, "", "");
    return "answered";
  };
  const signal = new AbortController().signal;
  const watching = new TwinWatch({ ...options, fallback: () => target(failing, "chat") }, library);
  expect(await watching.withFallback(signal, run)).toBe("answered");
  expect(calls).toEqual(["broken", "chat"]);
  const alone = new TwinWatch({ ...options, fallback: () => target(failing, "broken") }, library);
  await expect(alone.withFallback(signal, run)).rejects.toThrow("502");
});
