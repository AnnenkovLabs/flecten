import { expect, spyOn, test } from "bun:test";
import { mkdir, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { DaemonClient } from "../../src/daemon/client";
import { openPull, pushToPull } from "../../src/lines/github/publish";
import { blank } from "../../src/lines/github/store";
import { SandboxManager } from "../../src/sandbox/manager";
import { openSocket, waitFor } from "../helpers/daemon";
import { call, comment, end, git, issue, REPO, user, when } from "../helpers/fake-github";
import { scenario } from "../helpers/fake-github-scenario";

const sha = (char: string) => char.repeat(40);
const pull = (head: string, extra: object = {}) => ({
  ...issue(7),
  title: "Parser rewrite",
  user: user("alice"),
  head: { ref: head, sha: sha("a"), repo: { full_name: REPO } },
  base: { ref: "main", sha: sha("b"), repo: { full_name: REPO } },
  ...extra,
});
const identity = ["-c", "user.email=me@example.test", "-c", "user.name=Me"];

/** A local bare repository stands in for GitHub, with `main` and `feature` that both changed a.txt, or different files. */
async function remote(profile: string, path: string, clashing: boolean, deleted = false) {
  const root = join(profile, "remote");
  await mkdir(join(root, "acme"), { recursive: true });
  const bare = join(root, "acme", "widgets.git");
  await git(profile, "init", "--bare", "-b", "main", bare);
  process.env.FLECTEN_GITHUB_GIT = `file://${root}/`;
  await writeFile(join(path, "a.txt"), "alpha\nbeta\ngamma\n");
  await git(path, "commit", "-am", "base");
  await git(path, "checkout", "-b", "feature");
  await writeFile(join(path, clashing ? "a.txt" : "b.txt"), "alpha\nFEATURE\ngamma\n");
  await git(path, "add", ".");
  await git(path, "commit", "-m", "feature");
  await git(path, "checkout", "main");
  if (deleted) await git(path, "rm", "a.txt");
  else await writeFile(join(path, "a.txt"), "alpha\nMAIN\ngamma\n");
  await git(path, "commit", "-am", "main");
  await git(path, "push", bare, "main:main", "feature:feature");
  return bare;
}

const parents = async (bare: string, ref: string) =>
  (await git(bare, "rev-list", "--parents", "-n1", ref)).split(" ").slice(1);

test("a conflicted pull request is merged by the runtime, resolved by a task and pushed as a merge commit", async () => {
  let bare = "";
  await scenario(
    [end],
    async ({ github, gh, line, path, profile, turn }) => {
      const feature = await git(bare, "rev-parse", "feature");
      const main = await git(bare, "rev-parse", "main");
      github.state.pulls = [pull("feature")];
      github.state.detail = pull("feature", {
        mergeable_state: "dirty",
        head: { ref: "feature", sha: feature, repo: { full_name: REPO } },
        base: { ref: "main", sha: main, repo: { full_name: REPO } },
      });
      await gh.poller.cycle();
      const [sandboxId] = Object.keys(gh.app.store.data.merges);
      if (!sandboxId)
        throw new Error(
          `No merge was prepared: ${JSON.stringify(line.book.journal.at(-1))} ${JSON.stringify(github.state.log.slice(-8))}`,
        );
      await turn(`github:conflict:${REPO}#7:${feature}:${main}`);
      const box = (await new SandboxManager({ project: path }).list()).find(
        (s) => s.id === sandboxId,
      );
      if (!box) throw new Error("Missing sandbox");
      // The sandbox starts from the merge with its markers; the task only has to edit files.
      expect(await Bun.file(join(box.path, "a.txt")).text()).toContain("<<<<<<<");
      expect(gh.app.store.data.merges[sandboxId]).toMatchObject({ files: ["a.txt"] });
      const before = {
        status: await git(path, "status", "--porcelain"),
        head: await git(path, "rev-parse", "HEAD"),
        branch: await git(path, "branch", "--show-current"),
      };
      spyOn(line.tasks, "sandbox").mockResolvedValue(box);
      const push = () =>
        pushToPull(gh, line, {
          project: path,
          sandboxId,
          branch: "feature",
          signal: AbortSignal.timeout(60_000),
        });

      await expect(push()).rejects.toThrow("no changes");
      await writeFile(join(box.path, "note.txt"), "unrelated\n");
      await expect(push()).rejects.toThrow("still has conflict markers");

      // The branch moves while the task works: the merge is computed again from the new head.
      const clone = join(profile, "clone");
      await git(profile, "clone", "-b", "feature", bare, clone);
      await writeFile(join(clone, "c.txt"), "from someone else\n");
      await git(clone, "add", ".");
      await git(clone, ...identity, "commit", "-m", "more");
      await git(clone, "push", "origin", "feature");
      const moved = await git(bare, "rev-parse", "feature");

      await writeFile(join(box.path, "a.txt"), "alpha\nBOTH\ngamma\n");
      await push();
      expect(await parents(bare, "feature")).toEqual([moved, main]);
      expect(await git(bare, "show", "feature:a.txt")).toBe("alpha\nBOTH\ngamma");
      expect(await git(bare, "show", "feature:c.txt")).toBe("from someone else");
      expect(await git(bare, "merge-base", "--is-ancestor", moved, "feature")).toBe("");
      expect(gh.app.store.data.merges).toEqual({});
      expect({
        status: await git(path, "status", "--porcelain"),
        head: await git(path, "rev-parse", "HEAD"),
        branch: await git(path, "branch", "--show-current"),
      }).toEqual(before);
    },
    async (profile, path) => {
      bare = await remote(profile, path, true);
      // The default of Git for Windows: the sandbox gets CRLF files, the commit must not.
      await git(path, "config", "core.autocrlf", "true");
    },
  );
}, 120_000);

test("a pull request that merges cleanly after all gets the plain merge commit and no task", async () => {
  let bare = "";
  await scenario(
    [end],
    async ({ github, gh, line, turn, model }) => {
      github.state.pulls = [pull("feature")];
      github.state.detail = pull("feature", { mergeable_state: "dirty" });
      await gh.poller.cycle();
      expect(await parents(bare, "feature")).toHaveLength(2);
      expect(await git(bare, "show", "feature:b.txt")).toBe("alpha\nFEATURE\ngamma");
      expect(await git(bare, "show", "feature:a.txt")).toBe("alpha\nMAIN\ngamma");
      expect(await git(bare, "log", "-1", "--format=%an", "feature")).toBe("flecten-test[bot]");
      expect(gh.app.store.data.merges).toEqual({});
      expect(line.book.tasks).toHaveLength(0);
      await turn(`github:conflict:${REPO}#7:${sha("a")}:${sha("b")}`);
      expect(JSON.stringify(model.requests)).toContain("merged without a textual conflict");
    },
    async (profile, path) => {
      bare = await remote(profile, path, false);
    },
  );
}, 90_000);

test("open_pr pushes a new branch, opens a draft and links the Atlas card", async () => {
  await scenario(
    [],
    async ({ github, gh, line, runtime, path }) => {
      const box = await new SandboxManager({ project: path }).create({
        owner: { kind: "chat", label: "fix", sessionId: "s_card" },
      });
      await writeFile(join(box.path, "b.txt"), "two\n");
      spyOn(line.tasks, "sandbox").mockResolvedValue(box);
      const space = runtime.options.atlas.space("personal");
      const signal = AbortSignal.timeout(20_000);
      const at = new Date().toISOString();
      await space.saveBoard(
        "boards/work",
        {
          id: "work",
          name: "Work",
          columns: [{ id: "todo", title: "To do", role: "backlog" }],
          createdAt: at,
          updatedAt: at,
        },
        signal,
      );
      await space.card(
        "boards/work",
        {
          id: "card-1",
          title: "Fix it",
          status: "todo",
          description: "",
          priority: "normal",
          projectPath: null,
          sessionId: "s_card",
          provider: null,
          model: null,
          reasoning: null,
          variant: null,
          attachments: [],
          mentions: [],
          author: "user",
          createdAt: at,
          updatedAt: at,
        },
        signal,
      );
      const done = await openPull(gh, line, {
        project: path,
        sandboxId: box.id,
        title: "Add b",
        body: "Because.",
        closes: 9,
        signal,
      });
      expect(done).toMatchObject({ repo: REPO, number: 12 });
      const bare = join(
        process.env.FLECTEN_GITHUB_GIT?.slice("file://".length) ?? "",
        "acme/widgets.git",
      );
      expect(await git(bare, "show", `${done.branch}:b.txt`)).toBe("two");
      expect(done.branch).toStartWith(`flecten/${line.book.line.id}/add-b-`);
      expect(github.state.created[0]).toMatchObject({
        title: "Add b",
        head: done.branch,
        base: "main",
        draft: true,
        body: "Because.\n\nCloses #9",
      });
      expect(await space.board("boards/work", signal)).toMatchObject({
        cards: [{ pullRequest: { number: 12, state: "open" } }],
      });
    },
    async (profile, path) => {
      const root = join(profile, "remote");
      const bare = join(root, "acme", "widgets.git");
      await mkdir(join(root, "acme"), { recursive: true });
      await git(profile, "init", "--bare", "-b", "main", bare);
      await git(path, "push", bare, "main:main");
      process.env.FLECTEN_GITHUB_GIT = `file://${root}/`;
    },
  );
}, 90_000);

test("removing the flecten label stops the tasks bound to that issue only", async () => {
  await scenario([], async ({ gh, line, path }) => {
    const store = gh.app.store.data.binds;
    const lineId = line.book.line.id;
    store[`${path}/s_1`] = { repo: REPO, number: 9, lineId };
    store[`${path}/s_2`] = { repo: REPO, number: 10, lineId };
    const perform = spyOn(line.tasks, "perform").mockResolvedValue({} as never);
    await gh.deliver(
      "delivery-label",
      "issues",
      JSON.stringify({
        action: "unlabeled",
        label: { name: "flecten" },
        issue: issue(9),
        sender: user("alice"),
        repository: { full_name: REPO },
      }),
    );
    expect(perform).toHaveBeenCalledTimes(1);
    expect(perform.mock.calls[0]?.[0]).toEqual({
      operation: "stop",
      project: path,
      sessionId: "s_1",
    });
  });
});

test("a poll forgets the binds of gone or long settled tasks and old comment records", async () => {
  await scenario([], async ({ gh, line, path }) => {
    const { binds, comments } = gh.app.store.data;
    const bind = { repo: REPO, number: 9, lineId: line.book.line.id };
    const ago = (days: number) => Date.now() - days * 86_400_000;
    for (const [sessionId, state, days] of [
      ["s_running", "running", 30],
      ["s_recent", "finished", 6],
      ["s_old", "finished", 8],
    ] as const) {
      const at = new Date(ago(days)).toISOString();
      const task = { project: path, sessionId, title: sessionId, state };
      line.book.tasks.push({ ...task, startedAt: at, updatedAt: at });
    }
    for (const id of ["s_running", "s_recent", "s_old", "s_gone"]) binds[`${path}/${id}`] = bind;
    const record = { ...blank(bind.lineId) };
    comments["a#1"] = { ...record, updatedAt: ago(91) };
    comments["a#2"] = { ...record, updatedAt: ago(89) };
    comments["a#3"] = { ...record };
    await gh.poller.cycle();
    expect(Object.keys(binds)).toEqual([`${path}/s_running`, `${path}/s_recent`]);
    expect(Object.keys(comments)).toEqual(["a#2", "a#3"]);
    expect(comments["a#3"]?.updatedAt).toBeNumber();
  });
});

test("triage works in public or stays private, and a failing check reaches the line with its log", async () => {
  await scenario(
    [
      call("github", { operation: "labels", repo: REPO, number: 12, labels: ["bug"] }),
      call("github", { operation: "reply", repo: REPO, number: 12, body: "Which version?" }),
      end,
      end,
      end,
    ],
    async ({ github, gh, line, runtime, model, turn }) => {
      const triage = (triagePublic: boolean) =>
        runtime.update(line.book.line.id, {
          githubRepos: { [REPO]: { triage: true, triagePublic } },
        });
      const puts = () =>
        github.state.log.filter((r) => r.method === "PUT" && r.path.endsWith("/labels"));

      await triage(true);
      github.state.newIssues = [issue(12, { created_at: when(5), body: "It crashes." })];
      await gh.poller.cycle();
      await turn(`github:triage:${REPO}#12`);
      expect(puts()).toHaveLength(1);
      expect([...github.state.posted.values()].join()).toContain("Which version?");

      await triage(false);
      const asked = model.requests.length;
      github.state.newIssues = [
        ...github.state.newIssues,
        issue(13, { created_at: when(6), body: "Another." }),
      ];
      await gh.poller.cycle();
      await turn(`github:triage:${REPO}#13`);
      expect(puts()).toHaveLength(1);
      expect(github.state.posted.size).toBe(1);
      expect(JSON.stringify(model.requests.slice(asked))).toContain(
        "Do not comment or label on GitHub",
      );

      github.state.pulls = [pull("parser")];
      github.state.checks = [
        {
          id: 55,
          name: "ci",
          status: "completed",
          conclusion: "failure",
          head_sha: sha("a"),
          html_url: "https://github.test/run/55",
          app: { slug: "github-actions" },
        },
      ];
      await gh.poller.cycle();
      await turn("github:check:55");
      const text = JSON.stringify(model.requests.at(-1)?.messages);
      expect(text).toContain('Check \\"ci\\" ended with failure');
      expect(text).toContain("FAIL parser.test.ts: expected 1 got 2");
    },
  );
}, 90_000);

test("webhooks pass the real listener only with a valid signature and then reach the line once", async () => {
  const probe = Bun.serve({ port: 0, hostname: "127.0.0.1", fetch: () => new Response(null) });
  const url = `http://127.0.0.1:${probe.port}`;
  await probe.stop(true);
  await scenario(
    [call("github", { operation: "reply", repo: REPO, number: 7, body: "Got it." }), end],
    async ({ github, runtime, daemon, model, turn }) => {
      const body = JSON.stringify({
        action: "created",
        repository: { full_name: REPO },
        issue: issue(7, { pull_request: {} }),
        comment: {
          id: 300,
          html_url: `https://github.test/${REPO}/issues/7#issuecomment-300`,
          body: "@flecten-test hello from a webhook",
          user: user("alice"),
          created_at: when(5),
          updated_at: when(5),
        },
      });
      const sign = async (secret: string) => {
        const key = await crypto.subtle.importKey(
          "raw",
          new TextEncoder().encode(secret),
          { name: "HMAC", hash: "SHA-256" },
          false,
          ["sign"],
        );
        const mac = await crypto.subtle.sign("HMAC", key, new TextEncoder().encode(body));
        return `sha256=${Buffer.from(mac).toString("hex")}`;
      };
      const post = async (signature: string) =>
        (
          await fetch(`${url}/api/github/webhook`, {
            method: "POST",
            body,
            headers: {
              "x-hub-signature-256": signature,
              "x-github-delivery": "hook-1",
              "x-github-event": "issue_comment",
            },
          })
        ).status;
      const home = (await new DaemonClient(daemon.record).workspaces()).find((w) => w.lines);
      if (!home) throw new Error("Missing the Lines home of the server");
      const socket = await openSocket(daemon.record, home.id);
      const delivered = () =>
        socket.frames
          .filter((f) => f.message.type === "lines.echo")
          .map((f) => f.message.event as Record<string, unknown>)
          .filter((e) => e.kind === "github.delivery");

      expect(await post(await sign("wrong-secret"))).toBe(401);
      expect(await post("sha256=00")).toBe(401);
      await Bun.sleep(200);
      expect(delivered()).toHaveLength(0);

      // "whsec" is the secret the fake GitHub handed over when the App was created.
      expect(await post(await sign("whsec"))).toBe(202);
      await waitFor(() => delivered().length === 1);
      const { type: _type, ...event } = delivered()[0] ?? {};
      await runtime.relay(event);
      await turn("github:comment:300");
      expect(github.state.posted.size).toBe(1);

      // GitHub delivers again: the id was handled, so nothing more happens.
      const asked = model.requests.length;
      expect(await post(await sign("whsec"))).toBe(202);
      await waitFor(() => delivered().length === 2);
      await runtime.relay(delivered()[1] ?? {});
      expect(model.requests).toHaveLength(asked);
    },
    undefined,
    { url },
  );
}, 90_000);

/** The `github` tool pushes a prepared merge: textual conflicts need no card, a file that markers cannot show does. */
for (const deleted of [false, true]) {
  test(`through the github tool, a ${deleted ? "delete/modify" : "textual"} merge ${deleted ? "asks first" : "pushes without a card"}`, async () => {
    let bare = "";
    const scripts = [end];
    await scenario(
      scripts,
      async ({ github, gh, line, runtime, path, turn }) => {
        const feature = await git(bare, "rev-parse", "feature");
        const main = await git(bare, "rev-parse", "main");
        github.state.pulls = [pull("feature")];
        github.state.detail = pull("feature", {
          mergeable_state: "dirty",
          head: { ref: "feature", sha: feature, repo: { full_name: REPO } },
          base: { ref: "main", sha: main, repo: { full_name: REPO } },
        });
        await gh.poller.cycle();
        const [sandboxId] = Object.keys(gh.app.store.data.merges);
        if (!sandboxId) throw new Error("No merge was prepared");
        await turn(`github:conflict:${REPO}#7:${feature}:${main}`);
        const merge = gh.app.store.data.merges[sandboxId];
        expect(merge?.unsettled ?? []).toHaveLength(deleted ? 1 : 0);
        const box = (await new SandboxManager({ project: path }).list()).find(
          (s) => s.id === sandboxId,
        );
        if (!box) throw new Error("Missing sandbox");
        await writeFile(join(box.path, "a.txt"), "alpha\nBOTH\ngamma\n");
        spyOn(line.tasks, "sandbox").mockResolvedValue(box);
        scripts.push(
          call("github", { operation: "push", project: path, sandboxId, branch: "feature" }),
          end,
        );
        github.state.comments = [comment(400, "alice", "@flecten-test push it")];
        await gh.poller.cycle();
        const cards = () => runtime.state().inbox.filter((i) => i.title === "github");
        if (deleted) {
          await waitFor(() => cards().length > 0, 20_000);
          expect(JSON.stringify(cards())).toContain("deleted on one side and changed on the other");
          expect(await git(bare, "rev-parse", "feature")).toBe(feature);
          await runtime.inbox.respond(String(cards()[0]?.id), { approval: "allow_once" });
        }
        await turn("github:comment:400");
        if (!deleted) expect(cards()).toHaveLength(0);
        expect(await parents(bare, "feature")).toEqual([feature, main]);
        expect(await git(bare, "show", "feature:a.txt")).toBe("alpha\nBOTH\ngamma");
      },
      async (profile, path) => {
        bare = await remote(profile, path, true, deleted);
      },
    );
  }, 120_000);
}

test("a queued task takes its progress comment to the session it starts in", async () => {
  await scenario([], async ({ gh, line, path }) => {
    const { binds } = gh.app.store.data;
    const bind = { repo: REPO, number: 9, lineId: line.book.line.id };
    binds[`${path}/queued_1`] = bind;
    const at = new Date().toISOString();
    const item = { sessionId: "queued_1", project: path, title: "Later", threadId: "later" };
    line.tasks.queue.push({
      ...item,
      prompt: "Later",
      sandbox: false,
      computer: "Laptop",
      createdAt: at,
    });
    line.book.tasks.push({ ...item, state: "queued", startedAt: at, updatedAt: at });
    spyOn(line.tasks as never as { computers(): Promise<unknown> }, "computers").mockResolvedValue([
      { name: "Laptop", online: true, projects: [{ path }] },
    ]);
    let atRun: string[] = [];
    spyOn(line.tasks, "connect").mockResolvedValue(async () => {
      atRun = Object.keys(binds);
      return { ok: true };
    });
    await line.tasks.startQueued(line.signal);
    const sessionId = line.book.tasks.find((t) => t.threadId === "later")?.sessionId;
    expect(atRun).toEqual([`${path}/${sessionId}`]);
    expect(binds[`${path}/${sessionId}`]).toEqual(bind);
  });
});
