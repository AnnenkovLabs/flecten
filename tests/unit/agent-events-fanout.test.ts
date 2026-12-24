import { afterEach, expect, test } from "bun:test";
import type { AgentEvent } from "../../ui/src/lib/agent-protocol";
import { onAgentEvent } from "../../ui/src/lib/desktop";

const originalWindow = globalThis.window;
afterEach(() => {
  globalThis.window = originalWindow;
});

test("every listener of the window shares one bridge subscription", () => {
  const bridge = new Set<(event: AgentEvent) => void>();
  let subscriptions = 0;
  globalThis.window = {
    desktop: {
      agent: {
        onEvent(listener: (event: AgentEvent) => void) {
          subscriptions++;
          bridge.add(listener);
          return () => bridge.delete(listener);
        },
      },
    },
  } as unknown as Window & typeof globalThis;
  const event: AgentEvent = { type: "projects.changed" };
  const seen: string[] = [];
  const offFirst = onAgentEvent(() => seen.push("first"));
  const offSecond = onAgentEvent(() => seen.push("second"));
  for (const listener of bridge) listener(event);
  expect(seen).toEqual(["first", "second"]);
  expect(subscriptions).toBe(1);
  offFirst();
  offFirst();
  for (const listener of bridge) listener(event);
  expect(seen).toEqual(["first", "second", "second"]);
  offSecond();
  expect(bridge.size).toBe(0);
  onAgentEvent(() => seen.push("again"))();
  expect(subscriptions).toBe(2);
});
