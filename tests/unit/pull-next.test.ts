import { describe, expect, test } from "bun:test";
import type { Pull } from "../../shared/git";
import { pullNext } from "../../ui/src/lib/git/pull-next";

const clean: Pull = {
  repo: "owner/repo",
  number: 42,
  title: "Title",
  url: "https://github.com/owner/repo/pull/42",
  author: "author",
  state: "open",
  draft: false,
  head: "feature",
  headSha: "abc",
  base: "main",
  checks: "passing",
  review: "approved",
  merge: "clean",
  unresolved: 0,
  insertions: 1,
  deletions: 1,
  updatedAt: "2026-01-01T00:00:00Z",
};

describe("what is next for a pull request", () => {
  test("names the first thing that stands in the way", () => {
    // Every obstacle at once, then each one cleared in the order a person would clear it.
    let pull: Pull = {
      ...clean,
      draft: true,
      checks: "failing",
      review: "changes_requested",
      merge: "conflicting",
      unresolved: 2,
    };
    expect(pullNext(pull)).toBe("conflict");
    pull = { ...pull, merge: "behind" };
    expect(pullNext(pull)).toBe("checks");
    pull = { ...pull, checks: "pending" };
    expect(pullNext(pull)).toBe("review");
    pull = { ...pull, review: "required" };
    expect(pullNext(pull)).toBe("review");
    pull = { ...pull, unresolved: 0 };
    expect(pullNext(pull)).toBe("behind");
    pull = { ...pull, merge: "blocked" };
    expect(pullNext(pull)).toBe("draft");
    pull = { ...pull, draft: false };
    expect(pullNext(pull)).toBe("running");
    pull = { ...pull, checks: "passing" };
    expect(pullNext(pull)).toBe("approval");
    pull = { ...pull, review: "approved" };
    expect(pullNext(pull)).toBe("held");
    expect(pullNext({ ...pull, merge: "unknown" })).toBe("unknown");
    expect(pullNext(clean)).toBe("merge");
    expect(pullNext({ ...clean, state: "merged" })).toBe("merged");
    expect(pullNext({ ...clean, state: "closed", merge: "conflicting" })).toBe("closed");
  });
});
