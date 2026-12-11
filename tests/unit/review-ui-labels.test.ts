import { describe, expect, test } from "bun:test";
import {
  BUILTIN_LENSES,
  REVIEW_MODES,
  REVIEW_PRESETS,
  REVIEW_SEVERITIES,
} from "../../shared/review";
import { REVIEW_NOTE_CODES, REVIEW_SKIP_REASONS } from "../../shared/review-run";
import { t } from "../../ui/src/lib/i18n.svelte";
import {
  lensHint,
  lensLabel,
  lensName,
  modeHint,
  modeLabel,
  noteLabel,
  presetIssueLabel,
  presetLabel,
  severityLabel,
  skipLabel,
  startIssueLabel,
  stationLabel,
  targetLabel,
  timeLabel,
} from "../../ui/src/lib/review/labels";
import { areaPaths, changeStations, parseRange, railSpan } from "../../ui/src/lib/review/setup";
import { overview } from "../helpers/review-ui";

describe("review setup", () => {
  test("lays the change presets on a rail from the oldest start to uncommitted work", () => {
    const ready = { files: 2, additions: 3, deletions: 1 };
    const kinds = changeStations(REVIEW_PRESETS.map((kind) => ({ kind, ...ready }))).map(
      (preset) => preset.kind,
    );
    expect(kinds).toEqual(["since-release", "branch", "unpushed", "last-commit", "uncommitted"]);
    // Branch and release run on into the working tree; unpushed work ends at the last commit.
    expect(railSpan(kinds, 0)).toEqual({ from: 0, to: 4 });
    expect(railSpan(kinds, 2)).toEqual({ from: 2, to: 3 });
    expect(railSpan(kinds, 3)).toEqual({ from: 3, to: 3 });
    expect(railSpan(kinds, -1)).toBeNull();
    expect(changeStations(overview().presets).map((preset) => preset.kind)).toEqual([
      "last-commit",
    ]);
    expect(areaPaths([" a ", "a", "", "b"])).toEqual(["a", "b"]);
    expect(parseRange("a b c")).toBeNull();
    expect(parseRange("v1.0.0..HEAD")).toEqual({ from: "v1.0.0..HEAD" });
  });
});

describe("review labels", () => {
  test("every engine value has a label in the interface language", () => {
    const labels = [
      ...REVIEW_PRESETS.map(presetLabel),
      ...REVIEW_PRESETS.map((kind) => stationLabel(kind)),
      ...BUILTIN_LENSES.map(lensLabel),
      ...BUILTIN_LENSES.map(lensHint),
      ...REVIEW_MODES.map(modeLabel),
      ...REVIEW_MODES.map(modeHint),
      ...REVIEW_SEVERITIES.map(severityLabel),
      ...REVIEW_SKIP_REASONS.map(skipLabel),
      ...REVIEW_NOTE_CODES.map((code) => noteLabel({ code, detail: "7" })),
    ];
    for (const label of labels) expect(label.length).toBeGreaterThan(0);
    // The suite runs in Russian: a label equal to its English key would be a missing translation.
    expect(modeHint("single")).not.toBe("One reviewer covers every lens. Fast and cheap.");
    expect(stationLabel("unpushed")).not.toBe("Not pushed");
    expect(stationLabel("since-release", "v0.2.5")).toBe("v0.2.5");
    expect(stationLabel("branch", "origin/main")).toBe(stationLabel("branch"));
    expect(noteLabel({ code: "dropped", detail: "7" })).toContain("7");
    expect(noteLabel({ code: "dropped", detail: "7" })).not.toContain("{0}");
    expect(lensName("security")).toBe(lensLabel("security"));
    expect(lensName("Money math")).toBe("Money math");
    expect(lensName("toString")).toBe("toString");
    expect(startIssueLabel("preset", "no-upstream")).toBe(presetIssueLabel("no-upstream"));
    expect(startIssueLabel("range")).not.toBe(startIssueLabel("brief"));
    expect(startIssueLabel("scope")).not.toBe(startIssueLabel("brief"));
  });

  test("names a target the way the user set it", () => {
    expect(targetLabel({ kind: "project" })).toBe(t("Whole project"));
    expect(targetLabel({ kind: "last-commit" })).toBe(presetLabel("last-commit"));
    expect(targetLabel({ kind: "range", from: "main", to: "feature" })).toBe("main feature");
    expect(targetLabel({ kind: "paths", paths: ["src/auth", "docs"] })).toBe("src/auth, docs");
    expect(targetLabel({ kind: "paths", paths: ["src/auth"], title: "Auth" })).toBe("Auth");
    expect(targetLabel({ kind: "session", sessionId: "s1", title: "Login" })).toBe("Login");
    expect(targetLabel({ kind: "session", sessionId: "s1" })).toBe(t("Agent session"));
    expect(targetLabel({ kind: "brief", text: "The sign-in form" })).toBe("The sign-in form");
    expect(timeLabel("2026-06-15T10:00:00.000Z")).toContain("2026");
    expect(timeLabel("not a date")).toBe("");
  });
});
