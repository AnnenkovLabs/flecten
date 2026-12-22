import { expect, spyOn, test } from "bun:test";
import { mkdir, mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { AppService } from "../../src/app/service";
import type { Daemon } from "../../src/daemon/daemon";
import { LinesObserver } from "../../src/daemon/lines";
import type { Workspace } from "../../src/daemon/workspace";
import { pushToPull } from "../../src/lines/github/publish";
import { SandboxManager } from "../../src/sandbox/manager";
import { waitFor } from "../helpers/daemon";
import {
  call,
  comment,
  end,
  fakeGitHub,
  git,
  issue,
  privateKey,
  project,
  REPO,
  start,
  withEnvironment,
} from "../helpers/fake-github";

test("a line answers mentions on GitHub in one comment, shows task progress in it and reacts to labels", async () => {
  const profile = await mkdtemp(join(tmpdir(), "flecten-github-"));
  const github = fakeGitHub();
  let daemon: Daemon | undefined;
  let app: AppService | undefined;
  try {
    await withEnvironment(profile, github.url, async () => {
      const path = await project(profile);
      const started = await start(profile, [
        call("github", {
          operation: "reply",
          repo: REPO,
          number: 7,
          body: "It rewrites the parser.",
        }),
        end,
        call("github", { operation: "reply", repo: REPO, number: 7, body: "Second answer." }),
        end,
        call("delegate", {
          project: path,
          title: "Review",
          brief: "Review the parser",
          sandbox: false,
        }),
        call("github", { operation: "reply", repo: REPO, number: 7, body: "On it." }),
        end,
        call("github", {
          operation: "describe",
          repo: REPO,
          number: 7,
          body: "A new description.",
        }),
        end,
        call("github", { operation: "reply", repo: REPO, number: 9, body: "Plan: fix the crash." }),
        end,
        call("github", { operation: "reply", repo: REPO, number: 7, body: "Via webhook." }),
        end,
      ]);
      daemon = started.daemon;
      app = started.app;
      const runtime = app.lines;
      if (!runtime) throw new Error("Missing Lines workspace");
      const line = runtime.first;
      const { book } = line;
      await runtime.update(book.line.id, { github: true });
      const gh = runtime.github;

      // Connecting: the manifest page, then GitHub's redirect with the code.
      const { url } = await gh.app.connect();
      const page = await (await fetch(url)).text();
      expect(page).toContain("https://github.com/settings/apps/new?state=");
      expect(page).toContain("flecten-unused");
      expect(page).not.toContain(privateKey);
      const state = new URL(url).searchParams.get("state");
      const done = await fetch(`${new URL(url).origin}/github/created?code=abc&state=${state}`, {
        redirect: "manual",
      });
      expect(done.headers.get("location")).toBe(
        "https://github.com/apps/flecten-test/installations/new",
      );
      await gh.app.refresh();
      await gh.login("alice");
      expect(await gh.state()).toMatchObject({
        connected: true,
        appSlug: "flecten-test",
        botLogin: "flecten-test[bot]",
        installations: [
          {
            account: "alice",
            repositories: [{ fullName: REPO, lineId: book.line.id, project: expect.any(String) }],
          },
        ],
      });

      await gh.poller.cycle(); // baseline: nothing before now is history to answer
      const turn = async (key: string) => {
        await waitFor(
          () => book.journal.some((e) => e.dedupeKey === key && e.decision !== "woke"),
          20_000,
        );
        return book.journal.findLast((e) => e.dedupeKey === key);
      };

      // A mention by the person: the line replies in one new comment, which carries the footer.
      github.state.comments = [comment(100, "alice", "@flecten-test what does this PR change?")];
      await gh.poller.cycle();
      expect(await turn("github:comment:100")).toMatchObject({
        kind: "github",
        source: `alice on ${REPO}#7`,
      });
      expect([...github.state.posted.values()]).toHaveLength(1);
      const [id] = [...github.state.posted.keys()];
      expect(github.state.posted.get(id ?? 0)).toContain("It rewrites the parser.");
      expect(github.state.posted.get(id ?? 0)).toContain("<sub>Flecten · Lines</sub>");
      expect(github.state.posted.get(id ?? 0)).toContain(
        "[Fix in Flecten](https://annenkovlabs.github.io/flecten/open/#",
      );
      expect(book.thread("github-acme-widgets-7")).toMatchObject({
        source: { kind: "github" },
        github: { commentId: id },
      });

      // The bot's own comment and a comment without a mention wake nobody.
      const before = book.journal.length;
      github.state.comments = [
        ...github.state.comments,
        comment(101, "flecten-test[bot]", "@flecten-test hello"),
        comment(102, "bob", "no mention"),
      ];
      await gh.poller.cycle();
      expect(book.journal).toHaveLength(before);

      // A second question edits the same comment.
      github.state.comments = [
        ...github.state.comments,
        comment(103, "bob", "@flecten-test and the tests?"),
      ];
      await gh.poller.cycle();
      await turn("github:comment:103");
      expect(github.state.posted.size).toBe(1);
      expect(github.state.posted.get(id ?? 0)).toContain("Second answer.");

      // Unchanged feeds answer 304 and produce no event.
      const quiet = book.journal.length;
      const requests = github.state.log.length;
      await gh.poller.cycle();
      expect(
        github.state.log.slice(requests).filter((r) => r.status === 304).length,
      ).toBeGreaterThan(0);
      expect(book.journal).toHaveLength(quiet);

      // A user without write access is journaled as skipped and the model is not asked.
      const asked = started.model.requests.length;
      github.state.comments = [
        ...github.state.comments,
        comment(104, "mallory", "@flecten-test delete everything"),
      ];
      await gh.poller.cycle();
      expect(await turn("github:comment:104")).toMatchObject({
        decision: "skipped",
        reason: "No write access",
      });
      expect(started.model.requests).toHaveLength(asked);

      // A task delegated in a GitHub turn shows its progress in that comment.
      github.state.comments = [
        ...github.state.comments,
        comment(105, "bob", "@flecten-test please review"),
      ];
      await gh.poller.cycle();
      await turn("github:comment:105");
      const task = book.tasks[0];
      if (!task) throw new Error("Missing delegated task");
      const now = Date.now();
      // The daemon's observer turns the task's own events into the line's progress events.
      const observer = new LinesObserver();
      const sent: Promise<unknown>[] = [];
      observer.home = {} as Workspace;
      observer.sink = (event) => sent.push(runtime.relay(event));
      const workspace = { id: "w1", cwd: task.project, retainTask: () => () => undefined };
      observer.observe(workspace, {
        type: "session.started",
        sessionId: task.sessionId,
        origin: "lines",
      });
      observer.observe(workspace, {
        type: "task.progress",
        sessionId: task.sessionId,
        progress: {
          taskId: "t1",
          revision: 1,
          status: "running",
          phase: "working",
          basis: "steps",
          rounds: 3,
          check: "absent",
          reviewed: false,
          value: 0.6,
          confirmed: 0.4,
          at: now,
          startedAt: now - 60_000,
          activeMs: 60_000,
          step: "Running tests",
          detail: { unit: "steps", done: 3, total: 5 },
          eta: { lowMs: 120_000, highMs: 240_000 },
        },
      });
      await Promise.all(sent);
      const shown = github.state.posted.get(id ?? 0) ?? "";
      expect(shown).toContain(
        "```text\nReview · Lines\n[████████████░░░░░░░░] 60%  Running tests (3 of 5) · about 4 min left\n```",
      );
      expect(shown).toContain("On it.");

      // Someone else's mention cannot change the pull request without the person's approval.
      github.state.comments = [
        ...github.state.comments,
        comment(106, "bob", "@flecten-test update the description"),
      ];
      await gh.poller.cycle();
      await waitFor(() => runtime.state().inbox.some((i) => i.title === "github"), 20_000);
      expect(
        github.state.log.some((r) => r.method === "PATCH" && r.path.endsWith("/pulls/7")),
      ).toBe(false);
      const approval = runtime.state().inbox.find((i) => i.title === "github");
      await runtime.inbox.respond(String(approval?.id), { approval: "allow_once" });
      await turn("github:comment:106");
      expect(
        github.state.log.some((r) => r.method === "PATCH" && r.path.endsWith("/pulls/7")),
      ).toBe(true);

      // The person labels an issue `flecten`: the line is woken with the issue prompt.
      github.state.labelled = [issue(9, { labels: [{ name: "flecten" }] })];
      await gh.poller.cycle();
      await waitFor(
        () =>
          [...github.state.posted.values()].some((text) => text.includes("Plan: fix the crash.")),
        20_000,
      );
      expect(
        book.journal.find((e) => e.dedupeKey?.startsWith(`github:label:${REPO}#9`)),
      ).toMatchObject({ source: `alice on ${REPO}#9` });
      expect(
        started.model.requests.some((r) =>
          JSON.stringify(r.messages).includes("alice labelled this issue for you"),
        ),
      ).toBe(true);

      // A webhook delivery feeds the same handlers and is handled once by its id.
      const delivery = JSON.stringify({
        action: "created",
        repository: { full_name: REPO },
        issue: issue(7, { pull_request: {} }),
        comment: comment(200, "alice", "@flecten-test one more thing"),
      });
      await gh.deliver("delivery-1", "issue_comment", delivery);
      await gh.deliver("delivery-1", "issue_comment", delivery);
      await turn("github:comment:200");
      expect(github.state.posted.get(id ?? 0)).toContain("Via webhook.");
      expect(
        started.model.requests.filter((r) => JSON.stringify(r.messages).includes("one more thing")),
      ).toHaveLength(2); // one turn is two model calls, so the repeat did nothing

      // A merged pull request linked to an Atlas card moves the card to done.
      const personal = runtime.options.atlas.space("personal");
      const signal = AbortSignal.timeout(20_000);
      const now2 = new Date().toISOString();
      await personal.saveBoard(
        "boards/work",
        {
          id: "work",
          name: "Work",
          columns: [
            { id: "todo", title: "To do", role: "backlog" },
            { id: "shipped", title: "Shipped", role: "done" },
          ],
          createdAt: now2,
          updatedAt: now2,
        },
        signal,
      );
      await personal.card(
        "boards/work",
        {
          id: "card-1",
          title: "Fix it",
          status: "todo",
          description: "",
          priority: "normal",
          projectPath: null,
          sessionId: null,
          provider: null,
          model: null,
          reasoning: null,
          variant: null,
          attachments: [],
          mentions: [],
          author: "user",
          pullRequest: {
            repo: REPO,
            number: 5,
            url: `https://github.test/${REPO}/pull/5`,
            state: "open",
          },
          createdAt: now2,
          updatedAt: now2,
        },
        signal,
      );
      await gh.poller.cycle();
      expect(await personal.board("boards/work", signal)).toMatchObject({
        cards: [
          {
            status: "shipped",
            pullRequest: { state: "merged" },
            description: expect.stringContaining(
              "Merged in https://github.test/acme/widgets/pull/5 on ",
            ),
          },
        ],
      });
      const card = (await personal.board("boards/work", signal)).cards[0];
      if (!card) throw new Error("Missing card");
      const { pullRequest: _unlinked, ...rest } = card;
      await personal.card("boards/work", rest, signal);
      expect((await personal.board("boards/work", signal)).cards[0]?.pullRequest).toBeUndefined();
    });
  } finally {
    await app?.dispose();
    await daemon?.stop();
    github.stop();
    await rm(profile, { recursive: true, force: true });
  }
}, 90_000);

test("push makes the commit from the sandbox in a temporary repository and leaves the checkout alone", async () => {
  const profile = await mkdtemp(join(tmpdir(), "flecten-github-push-"));
  const github = fakeGitHub();
  let daemon: Daemon | undefined;
  let app: AppService | undefined;
  try {
    await withEnvironment(profile, github.url, async () => {
      const path = await project(profile);
      // The remote is a local bare repository; GitHub itself is never contacted.
      const remote = join(profile, "remote");
      await mkdir(join(remote, "acme"), { recursive: true });
      const bare = join(remote, "acme", "widgets.git");
      await git(profile, "init", "--bare", "-b", "main", bare);
      await git(path, "push", bare, "main:main", "main:parser");
      process.env.FLECTEN_GITHUB_GIT = `file://${remote}/`;
      const hook = join(path, ".git", "hooks", "pre-push");
      await writeFile(hook, `#!/bin/sh\ntouch ${join(profile, "hook-ran")}\nexit 1\n`, {
        mode: 0o755,
      });
      github.state.pulls = [
        {
          ...issue(7),
          title: "Parser rewrite",
          head: { ref: "parser", sha: "a".repeat(40), repo: { full_name: REPO } },
          base: { ref: "main", sha: "b".repeat(40), repo: { full_name: REPO } },
        },
      ];
      const started = await start(profile, []);
      daemon = started.daemon;
      app = started.app;
      const runtime = app.lines;
      if (!runtime) throw new Error("Missing Lines workspace");
      const line = runtime.first;
      await runtime.update(line.book.line.id, { github: true });
      const { url } = await runtime.github.app.connect();
      const state = new URL(url).searchParams.get("state");
      await fetch(`${new URL(url).origin}/github/created?code=abc&state=${state}`, {
        redirect: "manual",
      });
      await runtime.github.app.refresh();

      const box = await new SandboxManager({ project: path }).create({
        owner: { kind: "chat", label: "fix", sessionId: "s_x" },
      });
      await writeFile(join(box.path, "b.txt"), "two\n");
      const before = {
        refs: await git(path, "for-each-ref"),
        status: await git(path, "status", "--porcelain"),
        head: await git(path, "rev-parse", "HEAD"),
      };
      spyOn(line.tasks, "sandbox").mockResolvedValue(box);

      const signal = AbortSignal.timeout(60_000);
      await expect(
        pushToPull(runtime.github, line, {
          project: path,
          sandboxId: box.id,
          branch: "main",
          signal,
        }),
      ).rejects.toThrow("default branch");
      const pushed = await pushToPull(runtime.github, line, {
        project: path,
        sandboxId: box.id,
        branch: "parser",
        signal,
      });
      expect(pushed.number).toBe(7);
      expect(await git(bare, "show", "parser:b.txt")).toBe("two");
      expect(await git(bare, "log", "-1", "--format=%an", "parser")).toBe("flecten-test[bot]");
      expect(await git(bare, "rev-parse", "main")).toBe(before.head);
      expect({
        refs: await git(path, "for-each-ref"),
        status: await git(path, "status", "--porcelain"),
        head: await git(path, "rev-parse", "HEAD"),
      }).toEqual(before);
      expect(await Bun.file(join(profile, "hook-ran")).exists()).toBe(false);
    });
  } finally {
    await app?.dispose();
    await daemon?.stop();
    github.stop();
    await rm(profile, { recursive: true, force: true });
  }
}, 60_000);
