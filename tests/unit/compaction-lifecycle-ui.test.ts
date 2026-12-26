import { expect, test } from "bun:test";
import { applyCompaction, settleCompactions } from "../../ui/src/lib/run/compaction-row";
import type { ThreadItem } from "../../ui/src/lib/types";

test("one compaction is one thread row that moves only when it starts", () => {
  const items: ThreadItem[] = [];
  const event = (status: "scheduled" | "started") => ({
    type: "context.compaction" as const,
    sessionId: "s",
    id: "c_1",
    status,
    trigger: "manual" as const,
  });
  expect(applyCompaction(items, event("scheduled")).placed).toBe(false);
  items.push({ kind: "notice", id: "n", icon: "layers", tone: "info", text: "work" });
  expect(applyCompaction(items, event("started")).placed).toBe(true);
  applyCompaction(items, {
    type: "context.compacted",
    sessionId: "s",
    id: "c_1",
    pruned: 2,
    before: 182_000,
    after: 24_000,
    summary: "done so far",
  });
  settleCompactions(items, undefined, true);
  expect(items.map((item) => item.kind)).toEqual(["notice", "compaction"]);
  expect(items[1]).toMatchObject({ state: "done", after: 24_000, summary: "done so far" });
});
