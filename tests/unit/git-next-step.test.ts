import { expect, test } from "bun:test";
import type { GitStatus, Pull } from "../../shared/git";
import { nextStep } from "../../ui/src/lib/git/next-step";
import { branchSummary } from "../../ui/src/lib/git/presentation";

const base: GitStatus = {
  repository: true,
  cwd: "/p",
  branch: "feature",
  defaultBranch: "main",
  remote: { name: "origin", host: "github.com", repo: "a/b" },
  hasRemote: true,
  hasUpstream: true,
  ahead: 0,
  behind: 0,
  aheadOfDefault: 0,
  files: [],
  truncated: false,
  insertions: 0,
  deletions: 0,
  operation: null,
  sandbox: null,
  access: "ready",
  pull: null,
};
const file = { path: "a.ts", state: "modified", insertions: 1, deletions: 0 } as const;
const pull = { number: 7, state: "open" } as Pull;
const step = (change: Partial<GitStatus>) => nextStep({ ...base, ...change });

test("the Git button offers the step the repository needs", () => {
  expect(step({ repository: false })).toEqual({ kind: "run", action: "init" });
  expect(step({ files: [file] })).toEqual({ kind: "commit", action: "commit_push_pull" });
  expect(step({ files: [file], branch: "main" })).toEqual({
    kind: "commit",
    action: "commit_push",
  });
  expect(step({ files: [file], pull })).toEqual({ kind: "commit", action: "commit_push" });
  expect(step({ files: [file], behind: 1 })).toEqual({ kind: "commit", action: "commit" });
  expect(step({ ahead: 1, aheadOfDefault: 1 })).toEqual({ kind: "run", action: "open_pull" });
  expect(step({ ahead: 1, aheadOfDefault: 1, pull })).toEqual({ kind: "run", action: "push" });
  expect(step({ ahead: 1, aheadOfDefault: 1, access: "no_gh" })).toEqual({
    kind: "run",
    action: "push",
  });
  expect(step({ behind: 2 })).toEqual({ kind: "run", action: "update" });
  expect(step({ ahead: 1, behind: 1 })).toEqual({ kind: "blocked", reason: "diverged" });
  expect(step({ branch: null })).toEqual({ kind: "blocked", reason: "detached" });
  expect(step({ files: [{ ...file, state: "conflicted" }] })).toEqual({
    kind: "blocked",
    reason: "conflicts",
  });
  expect(step({ pull })).toEqual({ kind: "pull" });
  expect(step({})).toEqual({ kind: "none" });
});

test("the branch line names only what differs from the remote and the last commit", () => {
  const clean = { ahead: 0, behind: 0, insertions: 0, deletions: 0 };
  expect(branchSummary(clean)).toBe("");
  expect(branchSummary({ ...clean, ahead: 2, behind: 1 })).toBe("↑2 ↓1");
  expect(branchSummary({ ...clean, insertions: 7 })).toBe("+7 −0");
});
