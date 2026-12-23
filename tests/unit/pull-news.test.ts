import { describe, expect, test } from "bun:test";
import { type PullComment, type PullDetail, PullDetailSchema } from "../../shared/git";
import { collectNews } from "../../src/github/news";

function news(...args: Parameters<typeof collectNews>) {
  const { entries, ...result } = collectNews(...args);
  return { ...result, items: entries.map((entry) => entry.text) };
}

function detail(headSha = "123456789"): PullDetail {
  return PullDetailSchema.parse({
    pull: {
      repo: "owner/repo",
      number: 7,
      title: "Update the app",
      url: "https://github.com/owner/repo/pull/7",
      author: "alex",
      state: "open",
      draft: false,
      head: "feature",
      headSha,
      base: "main",
      checks: "failing",
      review: "none",
      merge: "clean",
      unresolved: 0,
      insertions: 1,
      deletions: 0,
      updatedAt: "2026-12-23T12:00:00Z",
    },
    body: "",
    labels: [],
    reviewers: [],
    methods: ["squash"],
    canWrite: true,
    autoMerge: false,
    checks: [{ id: "check-1", name: "build", state: "failed", required: true }],
    threads: [],
    reviews: [],
    comments: [],
    truncated: false,
  });
}

function comment(author: string): PullComment {
  return {
    id: "comment-1",
    author,
    body: "Please check this.\nThanks.",
    bot: false,
    url: "https://github.com/owner/repo/pull/7#issuecomment-1",
    createdAt: "2026-12-23T12:00:00Z",
  };
}

describe("pull request news", () => {
  test("takes a silent baseline", () => {
    const baseline = news(undefined, detail(), "alex");
    expect(baseline.items).toEqual([]);
    expect(baseline.seen.failed).toEqual(["check-1"]);
  });

  test("tells each failure once per head", () => {
    const initial = detail();
    initial.checks = [];
    const failed = news(news(undefined, initial, "alex").seen, detail(), "alex");
    expect(failed.items).toEqual(['Check "build" failed on 1234567.']);
    expect(news(failed.seen, detail(), "alex").items).toEqual([]);
    expect(news(failed.seen, detail("abcdef012"), "alex").items).toEqual([
      'Check "build" failed on abcdef0.',
    ]);
  });

  test("ignores the GitHub viewer's comments", () => {
    const next = detail();
    const before = news(undefined, next, "alex").seen;
    next.comments.push(comment("alex"));
    expect(news(before, next, "alex", new Map([["comment-1", next.pull.updatedAt]])).items).toEqual(
      [],
    );
  });

  test("only reports an eligible author's comment", () => {
    const next = detail();
    const before = news(undefined, next, "alex").seen;
    next.comments.push(comment("outsider"));
    expect(news(before, next, "alex", new Map()).items).toEqual([]);
    expect(news(before, next, "alex", new Map([["comment-1", next.pull.updatedAt]])).items).toEqual(
      ['outsider commented: "Please check this. Thanks."'],
    );
  });
});
