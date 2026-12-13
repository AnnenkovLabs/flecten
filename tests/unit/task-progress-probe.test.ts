import { expect, test } from "bun:test";
import type { LoopEvent } from "../../src/core/loop/types";
import { TaskProgressEstimator } from "../../src/core/progress/estimator";
import { ProgressProbe } from "../../src/core/progress/probe";
import type { ModelEvent } from "../../src/providers/types";
import { scriptedProvider } from "../helpers/fake-provider";

const usage = { input: 10000, cached: 9500, output: 16 };
const hot = { type: "usage", ...usage } as const;
const result = { type: "text", delta: '{"percent":75,"confidence":"high"}' } as const;
const end = { type: "done", reason: "end" } as const;
function harness(events: ModelEvent[]) {
  const provider = scriptedProvider([events]);
  const probe = new ProgressProbe();
  const charges: LoopEvent[] = [];
  const estimates: number[] = [];
  const progress = new TaskProgressEstimator("task", Date.now()).progress;
  return {
    provider,
    charges,
    estimates,
    probe,
    sample(activeMs = 35_000, rounds = 2, cached = 9500) {
      probe.sample(
        {
          request: {
            model: provider.model,
            system: "system",
            messages: [],
            tools: [],
            promptCacheKey: "chat",
            maxTokens: 4096,
          },
          provider,
          signal: new AbortController().signal,
          usage: { ...usage, cached },
          emit: (e) => charges.push(e),
        },
        { ...progress, activeMs, rounds },
        (estimate) => estimates.push(estimate.percent),
      );
    },
  };
}

test("skip short runs, cold prefixes, duplicate requests and an unexpectedly cold second branch", async () => {
  const h = harness([result, { ...hot, cached: 0 }, end]);
  h.sample(1000);
  h.sample(35000, 1);
  h.sample(35000, 2, 0);
  expect(h.provider.requests).toHaveLength(0);
  h.sample();
  h.sample(150000, 5);
  await Bun.sleep(0);
  h.sample(260000, 10);
  expect(h.provider.requests).toHaveLength(1);
  expect(h.charges[0]).toMatchObject({ type: "usage", purpose: "progress", usage: { cached: 0 } });
});

test("ignore low-confidence, invalid, tool, truncated, missing-receipt and cancelled estimates", async () => {
  for (const events of [
    [{ ...result, delta: '{"percent":100,"confidence":"high"}' }, hot, end],
    [{ ...result, delta: '{"percent":55,"confidence":"low"}' }, hot, end],
    [{ ...result, delta: "no json" }, hot, end],
    [result, { type: "tool_call", id: "1", name: "write", args: {} }, hot, end],
    [result, hot, { type: "done", reason: "max_tokens" }],
    [result, end],
  ] satisfies ModelEvent[][]) {
    const h = harness(events);
    h.sample();
    await Bun.sleep(0);
    expect(h.estimates).toEqual([]);
    expect(h.charges).toHaveLength(1);
  }
  const cancelled = harness([result, hot, end]);
  cancelled.sample();
  cancelled.probe.cancel();
  await Bun.sleep(0);
  expect(cancelled.estimates).toEqual([]);
  expect(cancelled.charges[0]?.type).toBe("usage.unavailable");
});
