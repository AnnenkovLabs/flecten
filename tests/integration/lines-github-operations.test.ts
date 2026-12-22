import { expect, test } from "bun:test";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { AppService } from "../../src/app/service";
import type { Daemon } from "../../src/daemon/daemon";
import {
  codeRules,
  githubStandards,
  linePrompt,
  withCodeRules,
} from "../../src/lines/github/rules";
import { githubTool } from "../../src/lines/github/tool";
import type { ToolContext } from "../../src/tools/types";
import { waitFor } from "../helpers/daemon";
import {
  end,
  fakeGitHub,
  issue,
  project,
  REPO,
  start,
  withEnvironment,
} from "../helpers/fake-github";

const base = `/repos/${REPO}`;
const pull = (number: number, login: string, sha: string) => ({
  ...issue(number, { title: `Bump lib ${number}`, user: { login, type: "Bot" } }),
  node_id: `PR_${number}`,
  created_at: "2020-01-01T00:00:00Z",
  head: { ref: `dependabot/${number}`, sha: sha.repeat(40), repo: { full_name: REPO } },
  base: { ref: "main", sha: "b".repeat(40), repo: { full_name: REPO } },
});

test("the github tool does the work of the standards, asks where it must, and bots wake a line once", async () => {
  const profile = await mkdtemp(join(tmpdir(), "flecten-github-ops-"));
  const github = fakeGitHub();
  let daemon: Daemon | undefined;
  let app: AppService | undefined;
  try {
    await withEnvironment(profile, github.url, async () => {
      await project(profile);
      const started = await start(profile, [end, end, end]);
      daemon = started.daemon;
      app = started.app;
      const runtime = app.lines;
      if (!runtime) throw new Error("Missing Lines workspace");
      const line = runtime.first;
      await runtime.update(line.book.line.id, { github: true });
      const gh = runtime.github;
      const { url } = await gh.app.connect();
      await fetch(
        `${new URL(url).origin}/github/created?code=abc&state=${new URL(url).searchParams.get("state")}`,
        {
          redirect: "manual",
        },
      );

      // Permissions: what the App lacks and what an installation has not accepted, with their pages.
      const granted = { metadata: "read", contents: "write", pull_requests: "write" };
      const sent: { method: string; path: string; body?: Record<string, unknown> | undefined }[] =
        [];
      const bots = [pull(21, "dependabot[bot]", "c"), pull(22, "dependabot[bot]", "d")];
      let alerts = [] as object[];
      github.state.route = (method, path, at, body) => {
        if (method !== "GET") sent.push({ method, path, body });
        if (path === "/app") return { permissions: { ...granted, issues: "write" } };
        if (path === "/app/installations")
          return [
            {
              id: 1,
              account: { login: "alice", type: "User" },
              permissions: granted,
              html_url: "https://github.com/settings/installations/1",
            },
          ];
        if (path === "/graphql")
          return {
            data: {
              repository: {
                mergeCommitAllowed: false,
                squashMergeAllowed: true,
                rebaseMergeAllowed: false,
                viewerDefaultMergeMethod: "SQUASH",
              },
            },
          };
        if (path === `${base}/pulls`) return bots;
        for (const item of bots) {
          if (path === `${base}/pulls/${item.number}`) return item;
          if (path === `${base}/commits/${item.head.sha}/check-runs`)
            return {
              check_runs: [
                {
                  id: item.number,
                  name: "test",
                  status: "completed",
                  conclusion: "failure",
                  head_sha: item.head.sha,
                },
              ],
            };
        }
        if (path === `${base}/dependabot/alerts`) return alerts;
        if (path === `${base}/secret-scanning/alerts`) {
          expect(at.searchParams.get("hide_secret")).toBe("true");
          return [
            {
              number: 3,
              html_url: "https://github.test/s/3",
              secret_type: "token",
              secret: "ghp_LEAKED",
            },
          ];
        }
        if (path === `${base}/secret-scanning/alerts/3/locations`)
          return [
            {
              type: "commit",
              details: { path: ".env", start_line: 2, commit_sha: "e".repeat(40) },
            },
          ];
        if (path === `${base}/code-scanning/alerts`)
          return new Response('{"message":"Resource not accessible by integration"}', {
            status: 403,
            headers: { "x-accepted-github-permissions": "security_events=read" },
          });
        if (method !== "GET" && path.startsWith(base)) return new Response("{}", { status: 200 });
        return undefined;
      };
      await gh.app.refresh();
      await gh.login("alice");
      const state = await gh.state();
      expect(state.needs.map((n) => [n.step, n.url])).toEqual([
        ["app", `https://github.com/settings/apps/flecten-test/permissions`],
        ["accept", "https://github.com/settings/installations/1"],
      ]);
      expect(state.needs[1]?.permissions).toEqual([{ name: "issues", level: "write" }]);

      const cards: string[] = [];
      let answer: "allow_once" | "deny" = "allow_once";
      const ctx = {
        cwd: profile,
        sessionId: "s",
        signal: AbortSignal.timeout(60_000),
        permissions: { decide: () => ({ policy: "ask", approvalId: "a", reason: "" }) },
        approvals: {
          wait: async (request: { request: { target: string } }) => {
            cards.push(request.request.target);
            return { choice: answer };
          },
        },
      } as unknown as ToolContext;
      const tool = githubTool(line, gh);
      const call = async (args: object) =>
        (await tool.execute(tool.schema.parse({ repo: REPO, ...args }), ctx)).output;

      // Alerts: the secret never comes through, and a missing permission is named.
      const report = await call({ operation: "alerts" });
      expect(report).toContain(".env:2");
      expect(report).not.toContain("ghp_LEAKED");
      expect(report).toContain("permission security_events (read)");

      // Missing fields are named together, before anyone is asked.
      const asked = cards.length;
      await expect(call({ operation: "describe" })).rejects.toThrow(
        "describe needs number and body.",
      );
      expect(cards).toHaveLength(asked);

      // Several merges: one card with all of them, each bound to the commit on it.
      answer = "deny";
      await expect(call({ operation: "merge", numbers: [21, 22] })).rejects.toThrow(
        "did not approve",
      );
      expect(sent.filter((s) => s.path.endsWith("/merge"))).toHaveLength(0);
      answer = "allow_once";
      cards.length = 0;
      expect(await call({ operation: "merge", numbers: [21, 22] })).toBe(
        "Merged #21.\nMerged #22.",
      );
      expect(cards).toHaveLength(1);
      expect(cards[0]).toContain("#21 Bump lib 21");
      expect(cards[0]).toContain("#22 Bump lib 22");
      expect(sent.find((s) => s.path === `${base}/pulls/21/merge`)?.body).toEqual({
        sha: "c".repeat(40),
        merge_method: "squash",
      });

      // In the person's own turn routine work needs no card; approving another's pull request does.
      line.book.current = { background: false } as never;
      cards.length = 0;
      await call({ operation: "rerun", run: 5 });
      await call({ operation: "review", number: 21, verdict: "comment", body: "Read it." });
      await call({ operation: "close", number: 21, reason: "duplicate" });
      expect(cards).toHaveLength(0);
      await call({ operation: "review", number: 21, verdict: "approve" });
      await call({ operation: "dismiss_alert", kind: "dependabot", number: 1, reason: "not_used" });
      expect(cards).toHaveLength(2);
      line.book.current = undefined;
      await call({ operation: "rerun", run: 5 });
      expect(cards).toHaveLength(3);

      // A watch only reads.
      const scout = githubTool(line, gh, true);
      expect(scout.schema.safeParse({ operation: "merge", repo: REPO }).success).toBe(false);
      await expect(
        scout.execute(
          scout.schema.parse({ operation: "labels", repo: REPO, number: 21, labels: [] }),
          ctx,
        ),
      ).rejects.toThrow("only reads");

      // Two failing updates and a new critical alert are one wake, and are not told twice.
      await gh.poller.cycle(); // baseline for the alerts
      const told = () =>
        line.book.journal.filter((e) => e.dedupeKey?.startsWith("github:dependencies:"));
      await waitFor(() => told().length === 1 && told()[0]?.decision !== "woke", 20_000);
      expect(told()[0]?.excerpt).toContain("Dependency news");
      alerts = [
        {
          number: 9,
          html_url: "https://github.test/d/9",
          security_advisory: { severity: "critical", summary: "Bad" },
          dependency: { package: { name: "lib" } },
        },
      ];
      await gh.poller.cycle();
      await waitFor(() => told().length === 2 && told()[1]?.decision !== "woke", 20_000);
      await gh.poller.cycle();
      expect(told()).toHaveLength(2);

      // The rules of code work come with the prompt and with every delegated brief.
      expect(linePrompt(line.book.line)).toEqual([githubStandards, codeRules]);
      expect(codeRules).toContain("## Rules for code work");
      expect(codeRules).not.toContain("license: MIT");
      expect(withCodeRules(line.book.line, "Fix it")).toBe(`Fix it\n\n${codeRules}`);
      expect(await line.memory.prompt(profile)).toContain(githubStandards);
    });
  } finally {
    await app?.dispose();
    await daemon?.stop();
    github.stop();
    await rm(profile, { recursive: true, force: true });
  }
}, 120_000);
