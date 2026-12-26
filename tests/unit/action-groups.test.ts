import { describe, expect, test } from "bun:test";
import { buildRunEntries, groupActions, ledgerEntries } from "../../ui/src/lib/run/action-groups";
import type { RunAction, RunTurn } from "../../ui/src/lib/types";

function call(id: string, tool: string | undefined, extra: Partial<RunAction> = {}): RunAction {
  return {
    id,
    ...(tool === undefined ? {} : { tool }),
    icon: "file",
    label: id,
    duration: "",
    ...extra,
  };
}

describe("action groups", () => {
  test("folds a streak of reads and searches into one entry", () => {
    const entries = groupActions([
      call("a", "read", { detail: { durationMs: 400 } }),
      call("b", "grep", { detail: { durationMs: 1100 } }),
      call("c", "read"),
      call("d", "glob"),
    ]);
    expect(entries).toHaveLength(1);
    const [group] = entries;
    if (group?.kind !== "group") throw new Error("expected a group");
    expect(group.id).toBe("group-a");
    expect(group.label).toBe("Прочитано файлов: 2 · Поисков: 2");
    expect(group.duration).toBe("1.5 с");
    expect(group.actions.map((action) => action.id)).toEqual(["a", "b", "c", "d"]);
  });

  test("a ledger keeps every call on its own line and names a series once", () => {
    const read = { label: "Read file" };
    const entries = ledgerEntries(
      groupActions([call("a", "read", read), call("b", "read", read), call("c", "edit")]),
    );
    expect(
      entries.map((entry) => entry.kind === "action" && [entry.action.id, entry.repeat]),
    ).toEqual([
      ["a", false],
      ["b", true],
      ["c", false],
    ]);
  });

  test("keeps a lone read, edits and notes as plain rows", () => {
    const entries = groupActions([
      call("a", "read"),
      call("b", "edit"),
      call("c", "grep"),
      call("note", undefined),
      call("d", "glob"),
    ]);
    expect(entries.map((entry) => entry.kind)).toEqual([
      "action",
      "action",
      "action",
      "action",
      "action",
    ]);
  });

  test("an edit splits two streaks and each keeps the id of its first call", () => {
    const entries = groupActions([
      call("a", "read"),
      call("b", "read"),
      call("c", "edit"),
      call("d", "grep"),
      call("e", "grep"),
      call("f", "grep"),
      call("g", "grep"),
      call("h", "grep"),
    ]);
    expect(entries.map((entry) => (entry.kind === "group" ? entry.id : entry.action.id))).toEqual([
      "group-a",
      "c",
      "group-d",
    ]);
    const last = entries[2];
    if (last?.kind !== "group") throw new Error("expected a group");
    expect(last.label).toBe("Поисков: 5");
    expect(entries[0]?.kind === "group" && entries[0].label).toBe("Прочитано файлов: 2");
  });

  test("a running or failed call shows on the closed group", () => {
    const [running] = groupActions([call("a", "read"), call("b", "grep", { running: true })]);
    if (running?.kind !== "group") throw new Error("expected a group");
    expect(running.running).toBe(true);
    expect(running.duration).toBe("…");
    expect(running.failed).toBe(false);

    const [failed] = groupActions([call("a", "read", { failed: true }), call("b", "read")]);
    if (failed?.kind !== "group") throw new Error("expected a group");
    expect(failed.failed).toBe(true);
    expect(failed.duration).toBe("");
  });

  test("buildRunEntries folds consecutive explore turns across reasoning-less boundaries", () => {
    const turns: RunTurn[] = [
      { index: 1, reasoning: "Inspect files", actions: [call("r1", "read")] },
      { index: 2, reasoning: "", actions: [call("r2", "grep"), call("r3", "read")] },
      { index: 3, reasoning: "", actions: [call("e1", "edit")] },
      { index: 4, reasoning: "Verify", actions: [call("b1", "bash")] },
    ];
    const entries = buildRunEntries(turns, []);
    expect(entries.map((entry) => entry.kind)).toEqual([
      "reasoning",
      "group",
      "action",
      "reasoning",
      "action",
    ]);
    const group = entries[1];
    if (group?.kind !== "group") throw new Error("expected cross-turn explore group");
    expect(group.actions.map((action) => action.id)).toEqual(["r1", "r2", "r3"]);
  });
});
