import { describe, expect, test } from "bun:test";
import { join } from "node:path";
import { changeStats, readChange } from "../../src/app/review/change";
import { buildReviewOverview } from "../../src/app/review/overview";
import {
  EMPTY_TREE,
  isReleaseTag,
  resolvePreset,
  resolveRange,
  safeRef,
} from "../../src/app/review/refs";
import { resolveReviewScope } from "../../src/app/review/resolve";
import { SessionFactsReader, sessionFacts } from "../../src/app/review/sessions";
import type { Event } from "../../src/core/types";
import { commitAll, git, tempProject, tempRepo, writeFiles } from "../helpers/review";

const NO_SESSIONS = { list: async () => [], read: async () => [] };

function written(sessionId: string, name: string, args: unknown, ok = true): Event {
  return {
    type: "tool.finished",
    sessionId,
    call: { id: `${name}-${JSON.stringify(args).length}`, name, args },
    result: { ok, output: "" },
  };
}

describe("review scope", () => {
  test("tells full releases from pre-releases and rejects option-like revisions", () => {
    for (const tag of ["v1.2.3", "1.4", "release-2.0", "pkg@1.0.0", "v2024.12.10"]) {
      expect(isReleaseTag(tag)).toBe(true);
    }
    for (const tag of ["v1.2.3-beta.1", "v2.0.0-rc1", "nightly", "v", "1.0.0+build"]) {
      expect(isReleaseTag(tag)).toBe(false);
    }
    expect(safeRef("main")).toBe(true);
    expect(safeRef("--output=/tmp/x")).toBe(false);
    expect(safeRef("a b")).toBe(false);
  });

  test("resolves presets and typed revisions against a real repository", async () => {
    const cwd = await tempRepo(
      { "src/a.ts": "export const a = 1;\n", ".gitignore": "node_modules\n" },
      "2026-01-01T10:00:00Z",
    );
    const first = git(cwd, ["rev-parse", "HEAD"]);
    git(cwd, ["tag", "v1.0.0"]);
    await writeFiles(cwd, { "src/a.ts": "export const a = 2;\n" });
    commitAll(cwd, "bump a", "2026-01-02T10:00:00Z");
    git(cwd, ["tag", "v1.1.0-beta.1"]);
    const second = git(cwd, ["rev-parse", "HEAD"]);

    await writeFiles(cwd, {
      "src/a.ts": "export const a = 3;\n",
      "src/new.ts": "export const fresh = true;\n",
      "assets/logo.png": "not really an image",
      "node_modules/x/index.js": "module.exports = 1;\n",
    });

    const release = await resolvePreset(cwd, "since-release");
    expect(release.range?.detail).toBe("v1.0.0");
    expect(release.range?.base).toBe(first);
    expect(release.range?.commits).toBe(1);
    expect((await resolvePreset(cwd, "unpushed")).issue).toBe("no-upstream");
    expect(await resolvePreset(cwd, "branch")).toEqual({
      issue: "on-default-branch",
      detail: "main",
    });
    const last = await resolvePreset(cwd, "last-commit");
    expect(last.range).toMatchObject({ base: first, head: second, detail: "bump a" });

    const uncommitted = await resolvePreset(cwd, "uncommitted");
    if (!uncommitted.range) throw new Error("expected a range");
    const change = await readChange(cwd, uncommitted.range);
    expect(change.files.map((file) => `${file.status} ${file.path}`)).toEqual([
      "modified src/a.ts",
      "added src/new.ts",
    ]);
    expect(change.files[0]?.changed).toEqual([[1, 1]]);
    expect(change.files[1]?.patch).toContain("+export const fresh = true;");
    expect(change.skipped).toEqual([{ path: "assets/logo.png", reason: "binary" }]);
    expect(await changeStats(cwd, uncommitted.range)).toEqual({
      files: 2,
      additions: 1,
      deletions: 1,
    });

    const reader = new SessionFactsReader(cwd, NO_SESSIONS);
    const scope = await resolveReviewScope(cwd, { kind: "last-commit" }, reader);
    expect(scope.kind).toBe("change");
    expect(scope.intent).toContain("bump a");
    // The working tree changed src/a.ts again after the reviewed commit.
    expect(scope.notes).toContainEqual({ code: "dirty-overlap", detail: "1" });

    const single = await resolveRange(cwd, "v1.0.0", undefined);
    expect(single).toMatchObject({ base: EMPTY_TREE, head: first, commits: 1 });
    const span = await resolveRange(cwd, "v1.0.0..HEAD", undefined);
    expect(span).toMatchObject({ base: first, head: second, commits: 1 });
    await expect(resolveRange(cwd, "--output=/tmp/x", undefined)).rejects.toThrow("cannot be used");
    await expect(resolveRange(cwd, "missing-branch", undefined)).rejects.toThrow("Unknown");

    git(cwd, ["checkout", "--quiet", "-b", "feature"]);
    commitAll(cwd, "feature work", "2026-01-03T10:00:00Z");
    const branch = await resolvePreset(cwd, "branch");
    expect(branch.range).toMatchObject({ base: second, detail: "main", commits: 1 });

    // HEAD is a full release and nothing changed since: compare with the release before it.
    git(cwd, ["tag", "v1.2.0"]);
    expect((await resolvePreset(cwd, "since-release")).range?.detail).toBe("v1.0.0");
    await writeFiles(cwd, { "src/a.ts": "export const a = 4;\n" });
    expect((await resolvePreset(cwd, "since-release")).range?.detail).toBe("v1.2.0");
  }, 60_000);

  test("reads what an agent session wrote and reviews it as a change", async () => {
    const cwd = await tempRepo({
      "src/kept.ts": "export const kept = 1;\n",
      "src/edited.ts": "export const edited = 1;\n",
    });
    await writeFiles(cwd, {
      "src/edited.ts": "export const edited = 2;\n",
      "src/created.ts": "export const created = true;\n",
    });
    const patch = [
      "*** Begin Patch",
      "*** Update File: src/kept.ts",
      "@@",
      "*** Add File: src/gone.ts",
      "*** End Patch",
    ].join("\n");
    const events: Event[] = [
      { type: "session.started", sessionId: "s1", provider: "p", model: "m", prompt: "Add login" },
      { type: "steer.applied", sessionId: "s1", text: "Also cover logout" },
      written("s1", "write", { path: join(cwd, "src/created.ts"), content: "" }),
      written("s1", "edit", { path: "./src/edited.ts", oldString: "1", newString: "2" }),
      written("s1", "apply_patch", { patch }),
      written("s1", "write", { path: "src/failed.ts", content: "" }, false),
      written("s1", "write", { path: "../outside.ts", content: "" }),
      written("s1", "read", { path: "src/only-read.ts" }),
      {
        type: "worker.event",
        sessionId: "s1",
        event: written("w1", "write", { path: "src/worker.ts", content: "" }),
      } as Event,
    ];
    const facts = sessionFacts(cwd, events);
    expect(facts.prompts).toEqual(["Add login", "Also cover logout"]);
    expect(facts.files).toEqual([
      "src/created.ts",
      "src/edited.ts",
      "src/kept.ts",
      "src/gone.ts",
      "src/worker.ts",
    ]);

    const source = {
      list: async () => [{ id: "s1", title: "Login", updatedAt: "2026-01-01T00:00:00.000Z" }],
      read: async () => events,
    };
    const reader = new SessionFactsReader(cwd, source);
    const scope = await resolveReviewScope(cwd, { kind: "session", sessionId: "s1" }, reader);
    expect(scope.kind).toBe("change");
    expect(scope.intent).toContain("Add login");
    expect(scope.files.map((file) => `${file.status} ${file.path}`)).toEqual([
      "added src/created.ts",
      "modified src/edited.ts",
      "present src/kept.ts",
    ]);

    const overview = await buildReviewOverview(cwd, reader, "rv_active");
    expect(overview.git).toBe(true);
    expect(overview.branch).toBe("main");
    expect(overview.sessions).toEqual([
      { id: "s1", title: "Login", updatedAt: "2026-01-01T00:00:00.000Z", files: 3 },
    ]);
    expect(overview.projectFiles).toBe(3);
    expect(overview.rules).toBe(false);
    expect(overview.activeRunId).toBe("rv_active");
    const kinds = overview.presets.map((preset) => `${preset.kind}:${preset.issue ?? "ready"}`);
    expect(kinds).toEqual([
      "uncommitted:ready",
      "last-commit:ready",
      "unpushed:no-upstream",
      "branch:on-default-branch",
      "since-release:no-release-tag",
    ]);
  }, 60_000);

  test("reviews areas as they stand and says why a target cannot start", async () => {
    const cwd = await tempProject({
      "src/auth/login.ts": "export const login = 1;\n",
      "src/auth/bun.lock": "{}\n",
      "src/dashboard/index.ts": "export const dashboard = 1;\n",
      "REVIEW.md": "Never log tokens.\n",
    });
    const reader = new SessionFactsReader(cwd, NO_SESSIONS);
    const area = await resolveReviewScope(cwd, { kind: "paths", paths: ["src/auth"] }, reader);
    expect(area.kind).toBe("area");
    expect(area.files.map((file) => file.path)).toEqual(["src/auth/login.ts"]);
    expect(area.skipped).toEqual([{ path: "src/auth/bun.lock", reason: "lock" }]);
    expect(area.rules).toContain("Never log tokens.");
    expect(area.notes).toContainEqual({ code: "rules" });

    const project = await resolveReviewScope(cwd, { kind: "project" }, reader);
    expect(project.files).toHaveLength(3);
    const overview = await buildReviewOverview(cwd, reader);
    expect(overview.git).toBe(false);
    expect(overview.rules).toBe(true);
    expect(overview.presets.every((preset) => preset.issue === "no-git")).toBe(true);

    const signIn = { kind: "brief", text: "The sign-in flow" } as const;
    const finder = async () => ["src/auth", "src/missing"];
    const described = await resolveReviewScope(cwd, signIn, reader, undefined, finder);
    expect(described.kind).toBe("area");
    expect(described.files.map((file) => file.path)).toEqual(["src/auth/login.ts"]);
    await expect(resolveReviewScope(cwd, signIn, reader)).rejects.toThrow("needs an agent");
    const nowhere = resolveReviewScope(cwd, signIn, reader, undefined, async () => ["bill/**"]);
    await expect(nowhere).rejects.toThrow("No project files match this description");

    const none = resolveReviewScope(cwd, { kind: "paths", paths: ["nope/**"] }, reader);
    await expect(none).rejects.toThrow("No project files match");
    const range = resolveReviewScope(cwd, { kind: "range", from: "HEAD" }, reader);
    await expect(range).rejects.toThrow("not a git repository");
    const preset = resolveReviewScope(cwd, { kind: "last-commit" }, reader);
    await expect(preset).rejects.toThrow("not available: no-git");
    const session = resolveReviewScope(cwd, { kind: "session", sessionId: "none" }, reader);
    await expect(session).rejects.toThrow("left no files");
  });
});
