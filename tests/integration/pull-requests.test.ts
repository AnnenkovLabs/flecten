import { afterEach, describe, expect, test } from "bun:test";
import { existsSync } from "node:fs";
import { join } from "node:path";
import { gitService } from "../../src/app/git-service";
import { PullLinks, pullKey } from "../../src/app/pull-links";
import { pullService } from "../../src/app/pull-service";
import { PullWatch } from "../../src/app/pull-watch";
import { HarnessConfigSchema } from "../../src/config/schema";
import type { Event, RoutedCommand } from "../../src/core/types";
import { emptyUsage } from "../../src/core/types/message";
import { mustGit } from "../../src/git/exec";
import { access, type GitHubRepo } from "../../src/github/api";
import { collectNews } from "../../src/github/news";
import { readPullSnapshot } from "../../src/github/read";
import { act, openPull } from "../../src/github/write";
import { fakeGh } from "../helpers/fake-gh";

const updatedAt = "2026-12-23T12:00:00Z";
const comment = {
  id: "comment-1",
  author: { login: "reviewer", __typename: "User" },
  authorAssociation: "MEMBER",
  url: "https://github.com/owner/repo/pull/7#discussion_r1",
  body: "Please try this.",
  createdAt: updatedAt,
  updatedAt,
};
const basePull = {
  id: "pull-7",
  number: 7,
  title: "Update the app",
  url: "https://github.com/owner/repo/pull/7",
  state: "OPEN",
  isDraft: false,
  headRefName: "feature",
  headRefOid: "1234567890",
  baseRefName: "main",
  author: { login: "author" },
  reviewDecision: "REVIEW_REQUIRED",
  mergeable: "MERGEABLE",
  mergeStateStatus: "UNSTABLE",
  additions: 4,
  deletions: 2,
  updatedAt,
  repository: { nameWithOwner: "owner/repo" },
  headRepository: { nameWithOwner: "owner/repo" },
};
const summary = {
  ...basePull,
  commits: {
    nodes: [
      {
        commit: {
          statusCheckRollup: {
            contexts: {
              checkRunCountsByState: [{ count: 1, state: "FAILURE" }],
              statusContextCountsByState: [],
            },
          },
        },
      },
    ],
  },
  reviewThreads: { totalCount: 1, nodes: [{ isResolved: false }] },
};
const branch = {
  repository: {
    pullRequests: {
      nodes: [{ ...summary, headRepository: { nameWithOwner: "fork/repo" } }, summary],
      pageInfo: { hasNextPage: false, endCursor: null },
    },
  },
};

function detail(failing = true, withComment = false) {
  return {
    viewer: { login: "viewer" },
    repository: {
      mergeCommitAllowed: true,
      squashMergeAllowed: true,
      rebaseMergeAllowed: false,
      viewerDefaultMergeMethod: "SQUASH",
      viewerPermission: "MAINTAIN",
      pullRequest: {
        ...basePull,
        body: "Description",
        autoMergeRequest: null,
        labels: { totalCount: 0, nodes: [] },
        reviewRequests: { totalCount: 0, nodes: [] },
        reviews: { totalCount: 0, nodes: [] },
        commits: {
          nodes: [
            {
              commit: {
                statusCheckRollup: {
                  contexts: {
                    totalCount: 2,
                    pageInfo: { hasNextPage: false, endCursor: null },
                    nodes: [
                      {
                        __typename: "CheckRun",
                        id: "check-1",
                        name: "build",
                        status: failing ? "COMPLETED" : "IN_PROGRESS",
                        conclusion: failing ? "FAILURE" : null,
                        isRequired: true,
                      },
                      {
                        __typename: "StatusContext",
                        id: "status-1",
                        context: "preview",
                        state: "SUCCESS",
                        isRequired: false,
                      },
                    ],
                  },
                },
              },
            },
          ],
        },
        reviewThreads: {
          totalCount: 101,
          nodes: [
            {
              id: "thread-1",
              path: "index.ts",
              line: 4,
              isResolved: false,
              isOutdated: false,
              firstComment: { nodes: [{ diffHunk: "@@ -1 +1 @@" }] },
              comments: { totalCount: 1, nodes: [comment] },
            },
          ],
        },
        comments: {
          totalCount: withComment ? 1 : 0,
          nodes: withComment ? [{ ...comment, id: "issue-comment" }] : [],
        },
      },
    },
  };
}

function target(cwd: string): GitHubRepo {
  return { cwd, host: "github.com", repo: "owner/repo" };
}

function finish(sessionId: string): Extract<Event, { type: "session.finished" }> {
  return {
    type: "session.finished",
    sessionId,
    result: {
      sessionId,
      pass: true,
      stopReason: "done",
      summary: "",
      turns: 1,
      usage: emptyUsage(),
    },
  };
}

let gh: Awaited<ReturnType<typeof fakeGh>> | undefined;
afterEach(async () => {
  await gh?.dispose();
  gh = undefined;
});

// The stand-in for `gh` is a script with a shebang line, which Windows cannot start by name.
describe.skipIf(process.platform === "win32")("project GitHub pull requests", () => {
  test("reports GitHub access for remote and login states", async () => {
    gh = await fakeGh({ auth: { "enterprise.example": 1, "github.com": 1 } });
    expect(await access(null, false)).toBe("no_remote");
    expect(await access(null, true)).toBe("other_host");
    const repo = target(gh.cwd);
    expect(await access(repo, true)).toBe("signed_out");
    expect(await access({ ...repo, host: "enterprise.example" }, true)).toBe("other_host");
    expect(await access({ ...repo, host: "github.example" }, true)).toBe("ready");
    // Flecten also looks where Homebrew puts it, and hosted Macs have a real one there.
    if (["/opt/homebrew/bin/gh", "/usr/local/bin/gh"].some((file) => existsSync(file))) return;
    const path = process.env.PATH;
    try {
      process.env.PATH = gh.cwd + "/missing";
      expect(await access({ ...repo, host: "missing.example" }, true)).toBe("no_gh");
    } finally {
      process.env.PATH = path;
    }
  });

  test("maps both kinds of checks, required checks and review threads", async () => {
    gh = await fakeGh({ graphql: { "query PullDetail": detail() } });
    const { detail: result } = await readPullSnapshot(target(gh.cwd), 7);
    expect(result.pull).toMatchObject({
      checks: "failing",
      merge: "clean",
      review: "required",
      unresolved: 1,
    });
    expect(result.checks).toMatchObject([
      { id: "check-1", state: "failed", required: true },
      { id: "status-1", state: "passed", required: false },
    ]);
    expect(result.threads[0]).toMatchObject({
      path: "index.ts",
      line: 4,
      hunk: "@@ -1 +1 @@",
      comments: [{ author: "reviewer" }],
    });
    expect(result.methods).toEqual(["squash", "merge"]);
    expect(result.canWrite).toBe(true);
    expect(result.truncated).toBe(true);
  });

  test("opening the branch returns its existing pull request", async () => {
    gh = await fakeGh({ graphql: { "query BranchPulls": branch } });
    const result = await openPull({
      cwd: gh.cwd,
      repo: target(gh.cwd),
      head: "feature",
      base: "main",
      title: "Ignored",
      body: "",
      draft: false,
    });
    expect(result).toMatchObject({ opened: false, pull: { number: 7, title: "Update the app" } });
    expect(await gh.calls()).toHaveLength(1);
  });

  test("merges at the expected head and refuses a moved head", async () => {
    gh = await fakeGh({
      graphql: {
        "query PullDetail": detail(),
        "mergePullRequest(input:": { mergePullRequest: { pullRequest: { id: "pull-7" } } },
      },
    });
    const repo = target(gh.cwd);
    const input = {
      operation: "merge",
      number: 7,
      method: "squash",
      headSha: basePull.headRefOid,
    } as const;
    await act(repo, input);
    const mutation = (await gh.calls()).find((call) =>
      call.body?.query.includes("mergePullRequest(input:"),
    );
    expect(mutation?.body?.variables.input).toMatchObject({ expectedHeadOid: basePull.headRefOid });
    await expect(act(repo, { ...input, headSha: "older" })).rejects.toThrow(
      "New commits arrived in this pull request. Look at them, then merge.",
    );
    const mutations = (await gh.calls()).filter((call) =>
      call.body?.query.includes("mergePullRequest(input:"),
    );
    expect(mutations).toHaveLength(1);
  });

  test("persists links and skips rediscovery after unlinking", async () => {
    gh = await fakeGh({ graphql: { "query PullDetail": detail(), "query BranchPulls": branch } });
    const {
      detail: { pull },
    } = await readPullSnapshot(target(gh.cwd), 7);
    const saved = new PullLinks(gh.cwd);
    await saved.link("s_chat", pull);
    expect((await new PullLinks(gh.cwd).list()).s_chat?.[0]?.pull).toEqual(pull);
    await saved.unlink("s_chat", pullKey(pull));

    function git(args: string[]) {
      const result = Bun.spawnSync(["git", ...args], {
        cwd: gh!.cwd,
        stdout: "pipe",
        stderr: "pipe",
      });
      if (result.exitCode !== 0) throw new Error(result.stderr.toString());
    }
    git(["init", "-b", "feature"]);
    git([
      "-c",
      "user.name=Test",
      "-c",
      "user.email=test@example.com",
      "commit",
      "--allow-empty",
      "-m",
      "Initial",
    ]);
    git(["remote", "add", "origin", "https://github.com/owner/repo.git"]);
    git(["symbolic-ref", "refs/remotes/origin/HEAD", "refs/remotes/origin/main"]);
    git(["update-ref", "refs/remotes/origin/main", "HEAD"]);
    const listeners = new Set<(event: Event) => void>();
    const publish = (event: Event) => {
      for (const listener of listeners) listener(event);
    };
    const pulls = pullService({
      cwd: gh.cwd,
      trusted: () => true,
      config: () => HarnessConfigSchema.parse({}),
      gitStatus: async () => {
        throw new Error("Unexpected status.");
      },
      gitChanged: () => {},
      pool: {
        activity: () => [],
        busy: () => false,
        getSessionId: () => undefined,
        send: async () => undefined,
        publish,
        subscribe: (listener) => {
          listeners.add(listener);
          return () => listeners.delete(listener);
        },
      },
    });
    try {
      for (const sessionId of ["s_chat", "s_other"]) {
        publish({ type: "tool.started", sessionId, call: { id: "call", name: "bash", args: {} } });
        publish(finish(sessionId));
      }
      await waitUntil(
        async () =>
          (await gh!.calls()).filter((call) => call.body?.query.includes("query BranchPulls"))
            .length === 2 && Boolean((await pulls.links()).s_other?.length),
      );
      expect((await pulls.links()).s_chat).toBeUndefined();
    } finally {
      await pulls.dispose();
    }
  });

  test("asks GitHub once per branch head until a Git action changes it", async () => {
    gh = await fakeGh({ graphql: { "query BranchPulls": branch } });
    const cwd = gh.cwd;
    const git = (...args: string[]) => mustGit(cwd, args);
    const bare = join(cwd, "bare.git");
    await git("init", "-b", "feature");
    await git("config", "user.name", "Test");
    await git("config", "user.email", "test@example.com");
    await git("config", "commit.gpgsign", "false");
    await git("commit", "--allow-empty", "-m", "Initial");
    await git("init", "--bare", bare);
    // Reads go to the GitHub address, pushes to a folder: nothing leaves the machine.
    await git("remote", "add", "origin", "https://github.com/owner/repo.git");
    await git("remote", "set-url", "--push", "origin", bare);
    await git("symbolic-ref", "refs/remotes/origin/HEAD", "refs/remotes/origin/main");

    const pool = {
      activity: () => [],
      busy: () => false,
      getSessionId: () => undefined,
      send: async () => undefined,
      publish: () => {},
      subscribe: () => () => {},
    };
    const pulls = pullService({
      cwd,
      pool,
      trusted: () => true,
      config: () => HarnessConfigSchema.parse({}),
      gitStatus: (id) => service.status(id),
      gitChanged: () => {},
    });
    const service = gitService({ project: cwd, pool, pulls, generate: async () => "" });
    const lookups = async () =>
      (await gh!.calls()).filter((call) => call.body?.query.includes("query BranchPulls")).length;
    try {
      const both = await Promise.all([service.status(), service.status()]);
      expect(both.map((status) => status.pull?.number)).toEqual([7, 7]);
      expect((await service.status()).pull?.number).toBe(7);
      expect(await lookups()).toBe(1);

      await git("commit", "--allow-empty", "-m", "Next");
      await service.status();
      expect(await lookups()).toBe(2);

      await service.run({
        type: "git.run",
        actionId: "push",
        action: "push",
        expectedBranch: "feature",
      });
      expect(await lookups()).toBe(3);
      await service.status();
      expect(await lookups()).toBe(3);

      await git("symbolic-ref", "refs/remotes/origin/HEAD", "refs/remotes/origin/feature");
      await git("commit", "--allow-empty", "-m", "Default");
      expect((await service.status()).pull).toBeNull();
      expect(await lookups()).toBe(3);
    } finally {
      await service.dispose();
      await pulls.dispose();
    }
  });

  test("defers news while the chat is busy and wakes it once with an internal run", async () => {
    gh = await fakeGh({ graphql: { "query PullDetail": detail(false) } });
    const repo = target(gh.cwd);
    const snapshot = await readPullSnapshot(repo, 7);
    const links = new PullLinks(gh.cwd);
    const key = pullKey(snapshot.detail.pull);
    await links.link("s_chat", snapshot.detail.pull);
    await links.update("s_chat", key, (link) => ({
      ...link,
      watching: true,
      seen: collectNews(undefined, snapshot.detail, snapshot.viewer, snapshot.associations).seen,
    }));
    const sent: RoutedCommand[] = [];
    let busy = true;
    const watch = new PullWatch({
      cwd: gh.cwd,
      links,
      read: readPullSnapshot,
      trusted: () => true,
      busy: () => busy,
      send: async (command) => {
        sent.push(command);
      },
      suppressEnd: () => false,
      error: (error) => {
        throw error;
      },
    });
    try {
      await gh.configure({ graphql: { "query PullDetail": detail(true) } });
      await watch.poll();
      expect(sent).toEqual([]);
      busy = false;
      watch.note(finish("s_chat"));
      await waitUntil(async () => sent.length === 1);
      expect(sent[0]).toMatchObject({ type: "run", sessionId: "s_chat", internal: true });
      expect(sent[0]?.type === "run" && sent[0].prompt).toContain(
        '- Check "build" failed on 1234567.',
      );
      await watch.poll();
      expect(sent).toHaveLength(1);
    } finally {
      await watch.dispose();
    }
  });
});

async function waitUntil(condition: () => Promise<boolean>) {
  const end = Date.now() + 3_000;
  while (!(await condition())) {
    if (Date.now() >= end) throw new Error("Timed out waiting for the pull request.");
    await Bun.sleep(10);
  }
}
