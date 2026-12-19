import { afterEach, beforeEach, expect, test } from "bun:test";
import type { SkillCardsSnapshot } from "../../shared/skills";
import type { Event } from "../../src/core/types";
import { t } from "../../ui/src/lib/i18n.svelte";
import { TaskView } from "../../ui/src/lib/run/view.svelte";
import { SkillCardsStore } from "../../ui/src/lib/skill-cards.svelte";

const saved = ["window", "localStorage"].map(
  (key) => [key, Object.getOwnPropertyDescriptor(globalThis, key)] as const,
);
let snapshot: SkillCardsSnapshot;
let sent: Array<{ type: string; requestId: string }>;

beforeEach(() => {
  snapshot = {
    enabled: true,
    state: "idle",
    ready: [],
    missing: ["release", "review"],
    progress: { total: 0, done: 0 },
    failed: [],
    usage: { input: 0, output: 0, cached: 0 },
  };
  sent = [];
  const listeners = new Set<(event: unknown) => void>();
  const values = new Map<string, string>();
  Object.defineProperty(globalThis, "localStorage", {
    configurable: true,
    value: {
      getItem: (key: string) => values.get(key) ?? null,
      setItem: (key: string, value: string) => values.set(key, value),
    },
  });
  Object.defineProperty(globalThis, "window", {
    configurable: true,
    value: {
      desktop: {
        agent: {
          onEvent(listener: (event: unknown) => void) {
            listeners.add(listener);
            return () => listeners.delete(listener);
          },
          send(command: { type: string; requestId: string }) {
            sent.push(command);
            if (command.type === "skills.cards.write") snapshot = { ...snapshot, state: "writing" };
            const reply = {
              type: "response",
              requestId: command.requestId,
              ok: true,
              skillCards: structuredClone(snapshot),
            };
            queueMicrotask(() => {
              for (const listener of [...listeners]) listener(reply);
            });
            return true;
          },
        },
      },
    },
  });
});
afterEach(() => {
  for (const [key, descriptor] of saved) {
    if (descriptor) Object.defineProperty(globalThis, key, descriptor);
    else Reflect.deleteProperty(globalThis, key);
  }
});

test("a declined offer returns only when another skill has no metadata", async () => {
  const store = new SkillCardsStore();
  await store.offer();
  expect(store.open).toBe(true);
  store.close();
  await store.offer();
  expect(store.open).toBe(false);

  snapshot = { ...snapshot, missing: ["release", "review", "deploy"] };
  const afterRestart = new SkillCardsStore();
  await afterRestart.offer();
  expect(afterRestart.open).toBe(true);
});

test("nothing is offered when selection is off or every skill has metadata", async () => {
  snapshot = { ...snapshot, enabled: false };
  const store = new SkillCardsStore();
  await store.offer();
  snapshot = { ...snapshot, enabled: true, missing: [] };
  await store.offer();
  expect(store.open).toBe(false);
});

test("hiding the window during the job does not count as declining", async () => {
  const store = new SkillCardsStore();
  await store.offer();
  await store.write({ provider: "local", model: "test", reasoning: "low" });
  expect(sent.at(-1)).toMatchObject({
    type: "skills.cards.write",
    model: { provider: "local", model: "test", reasoning: "low" },
  });
  expect(store.writing).toBe(true);
  store.close();
  store.dispose();
  snapshot = { ...snapshot, state: "cancelled" };
  await store.load();
  await store.offer();
  expect(store.open).toBe(true);
});

test("the thread names delivered skills for both a single agent and the Worker", () => {
  const notice = {
    type: "notice.applied",
    sessionId: "s",
    text: "# Working knowledge for this task",
    skillReferences: [
      {
        name: "release",
        revision: "r",
        directory: "/skills/release",
        resources: [],
        trust: "trusted",
      },
    ],
  } satisfies Event;
  for (const event of [
    notice,
    { type: "worker.event", sessionId: "s", event: { ...notice, sessionId: "s_worker" } } as const,
  ]) {
    const view = new TaskView({ checkpointSaved() {} });
    view.restore([event]);
    expect(JSON.stringify(view.thread.items)).toContain(t("Skills added to the context"));
    expect(JSON.stringify(view.thread.items)).toContain('"meta":"release"');
  }
});
