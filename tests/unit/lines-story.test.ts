import { beforeEach, describe, expect, test } from "bun:test";
import { LINES_GATE_FAILED, type LinesJournalEntry } from "../../shared/lines";
import { DEFAULT_DESTRUCTIVE_RULES } from "../../src/security/destructive";
import { setLocale } from "../../ui/src/lib/i18n.svelte";
import { riskLine } from "../../ui/src/lib/lines/risks";
import { story } from "../../ui/src/lib/lines/story";

const entry = (fields: Partial<LinesJournalEntry>): LinesJournalEntry => ({
  id: "1",
  at: "2026-12-24T10:00:00.000Z",
  kind: "action",
  source: "Ship 0.3",
  decision: "silent",
  reason: "code",
  ...fields,
});

describe("what a journal entry says", () => {
  beforeEach(() => setLocale("en"));

  test("an act keeps its note and names the project", () => {
    expect(
      story(entry({ act: "thread.done", note: "Released.", project: "/home/me/flecten" })),
    ).toEqual({ title: "Ship 0.3", what: "flecten · Finished", note: "Released." });
    expect(story(entry({ act: "person.done", note: "Marked done." })).note).toBeUndefined();
  });

  test("a held entry says why it waits", () => {
    const held = { decision: "held", reason: "initiative_off" } as const;
    expect(story(entry({ kind: "watch", ...held })).what).toBe(
      "Not told yet: waits for the digest",
    );
    expect(story(entry({ kind: "task", act: "task.finished", ...held })).what).toBe(
      "Task finished · waits for the digest",
    );
  });

  test("a failed watch", () => {
    expect(story(entry({ kind: "watch", decision: "failed", reason: "HTTP 500" }))).toEqual({
      title: "Ship 0.3",
      what: "Could not check",
    });
  });

  test("codes are never shown", () => {
    const said = story(
      entry({
        kind: "watch",
        decision: "skipped",
        reason: LINES_GATE_FAILED,
        gateReason: LINES_GATE_FAILED,
      }),
    );
    expect(Object.values(said).join(" ")).not.toContain(LINES_GATE_FAILED);
  });

  test("an old action entry without an act", () => {
    expect(story(entry({ reason: "Changed thread ship-0-3" }))).toEqual({
      title: "Ship 0.3",
      what: "Changed",
    });
  });
});

test("a risk says what happens to the person's work, once", () => {
  setLocale("en");
  const risks = [
    { id: "git-reset-hard", label: "Hard reset working tree and HEAD" },
    { id: "git-stash-drop", label: "Drop stash entry" },
    { id: "git-stash-clear", label: "Clear all stashes" },
    { id: "github-merge" },
  ];
  expect(riskLine(risks)).toBe(
    "Discards changes that are not committed · Deletes changes set aside in Git",
  );
});

test("every destructive rule has words for the person", () => {
  setLocale("ru");
  for (const { id, label } of DEFAULT_DESTRUCTIVE_RULES)
    expect(riskLine([{ id, label }])).not.toBe(label);
});
