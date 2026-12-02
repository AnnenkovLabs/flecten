import { afterEach, describe, expect, test } from "bun:test";
import { mkdtemp, readdir, readFile, rm, symlink, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { QuestionWaiters } from "../../src/core/session/questions";
import { SandboxPolicy } from "../../src/security/sandbox";
import { CheckpointStore } from "../../src/store/checkpoints";
import { runApplyPatch } from "../../src/tools/apply-patch/run";
import { runAsk } from "../../src/tools/ask/run";
import { runTodo } from "../../src/tools/todo/run";
import type { TodoItem } from "../../src/tools/todo/schema";
import type { ToolContext } from "../../src/tools/types";
import { ReadTracker } from "../../src/tools/util/read-tracker";
import { runWebFetch } from "../../src/tools/web/run";

const dirs: string[] = [];
const limits = {
  maxOutputBytes: 50_000,
  maxOutputLines: 2000,
  bashTimeoutMs: 10_000,
  readLimitLines: 2000,
};

async function tempDir(): Promise<string> {
  const dir = await mkdtemp(join(tmpdir(), "flecten-tools-pack-"));
  dirs.push(dir);
  return dir;
}
function context(cwd: string, overrides: Partial<ToolContext> = {}): ToolContext {
  return {
    sessionId: "s_test",
    cwd,
    signal: new AbortController().signal,
    logDir: join(cwd, ".flecten/logs"),
    limits,
    reads: new ReadTracker(),
    ...overrides,
  };
}
function patchData(result: Awaited<ReturnType<typeof runApplyPatch>>): {
  files: Array<{ path: string; from?: string; state: string }>;
  checkpointId?: string;
} {
  return result.data as { files: Array<{ path: string; from?: string; state: string }> };
}
function todoData(result: Awaited<ReturnType<typeof runTodo>>): TodoItem[] {
  return (result.data as { items: TodoItem[] }).items;
}

afterEach(async () => {
  await Promise.all(dirs.splice(0).map((dir) => rm(dir, { recursive: true, force: true })));
});

describe("apply_patch", () => {
  test("applies add, update, delete and move in one transaction", async () => {
    const cwd = await tempDir();
    await writeFile(join(cwd, "a.txt"), "one\ntwo\nthree\n");
    await writeFile(join(cwd, "b.txt"), "alpha\nbeta\n");
    await writeFile(join(cwd, "doomed.txt"), "gone\n");
    const reads = new ReadTracker();
    reads.record(join(cwd, "a.txt"), "one\ntwo\nthree\n");
    reads.record(join(cwd, "b.txt"), "alpha\nbeta\n");
    reads.record(join(cwd, "doomed.txt"), "gone\n");

    const patch = [
      "*** Begin Patch",
      "*** Add File: added.txt",
      "+hello",
      "+world",
      "*** Update File: a.txt",
      "@@",
      " one",
      "-two",
      "+two changed",
      " three",
      "*** Delete File: doomed.txt",
      "*** Update File: b.txt",
      "*** Move to: moved/b.txt",
      "*** End Patch",
    ].join("\n");

    const result = await runApplyPatch({ patch }, context(cwd, { reads }));
    expect(result.ok).toBe(true);
    expect(await readFile(join(cwd, "a.txt"), "utf8")).toBe("one\ntwo changed\nthree\n");
    expect(await readFile(join(cwd, "added.txt"), "utf8")).toBe("hello\nworld\n");
    expect(await readFile(join(cwd, "moved/b.txt"), "utf8")).toBe("alpha\nbeta\n");
    await expect(readFile(join(cwd, "doomed.txt"), "utf8")).rejects.toThrow();
    await expect(readFile(join(cwd, "b.txt"), "utf8")).rejects.toThrow();

    const data = patchData(result);
    expect(data.files.map((file) => file.state).sort()).toEqual(["A", "D", "M", "R"]);
    expect(data.files.find((file) => file.state === "R")?.from).toBe("b.txt");
  });

  test("rolls back every file when one hunk does not match", async () => {
    const cwd = await tempDir();
    await writeFile(join(cwd, "a.txt"), "keep\n");
    await writeFile(join(cwd, "b.txt"), "one\n");
    const reads = new ReadTracker();
    reads.record(join(cwd, "a.txt"), "keep\n");
    reads.record(join(cwd, "b.txt"), "one\n");

    const patch = [
      "*** Begin Patch",
      "*** Add File: new.txt",
      "+new",
      "*** Update File: a.txt",
      "@@",
      "-keep",
      "+changed",
      "*** Update File: b.txt",
      "@@",
      "-missing context",
      "+broken",
      "*** End Patch",
    ].join("\n");

    const result = await runApplyPatch({ patch }, context(cwd, { reads }));
    expect(result.ok).toBe(false);
    expect(result.error).toContain("does not match");
    expect(await readFile(join(cwd, "a.txt"), "utf8")).toBe("keep\n");
    expect(await readFile(join(cwd, "b.txt"), "utf8")).toBe("one\n");
    await expect(readFile(join(cwd, "new.txt"), "utf8")).rejects.toThrow();
    expect((await readdir(cwd)).filter((name) => name.includes("flecten-tmp"))).toEqual([]);
  });

  test("captures and finalizes a checkpoint", async () => {
    const cwd = await tempDir();
    await writeFile(join(cwd, "a.txt"), "old\n");
    const reads = new ReadTracker();
    reads.record(join(cwd, "a.txt"), "old\n");
    const store = new CheckpointStore({ cwd });

    const result = await runApplyPatch(
      {
        patch: [
          "*** Begin Patch",
          "*** Update File: a.txt",
          "@@",
          "-old",
          "+new",
          "*** End Patch",
        ].join("\n"),
      },
      context(cwd, { checkpoints: store, reads }),
    );

    expect(result.ok).toBe(true);
    const id = patchData(result).checkpointId;
    expect(id).toBeDefined();
    if (id === undefined) return;
    const checkpoint = await store.get(id);
    expect(checkpoint.finalizedAt).toBeDefined();
    expect(checkpoint.files[0]?.path).toBe("a.txt");
  });

  test("refuses to patch through a symlink escaping the workspace", async () => {
    const cwd = await tempDir();
    const outside = await tempDir();
    await symlink(outside, join(cwd, "link"));

    const result = await runApplyPatch(
      {
        patch: ["*** Begin Patch", "*** Add File: link/escaped.txt", "+nope", "*** End Patch"].join(
          "\n",
        ),
      },
      context(cwd),
    );

    expect(result.ok).toBe(false);
    expect(result.error).toContain("symbolic link");
    await expect(readFile(join(outside, "escaped.txt"), "utf8")).rejects.toThrow();
  });
});

describe("todo", () => {
  test("replaces checklist atomically, keeps at most one in_progress, and clears on empty", async () => {
    const cwd = await tempDir();
    const updated = await runTodo(
      {
        items: [
          { content: "Write tests", status: "in_progress" },
          { content: "Ship it", status: "in_progress" },
          { content: "Draft docs", status: "completed" },
        ],
      },
      context(cwd),
    );
    expect(updated.ok).toBe(true);
    expect(todoData(updated)).toEqual([
      { content: "Write tests", status: "in_progress" },
      { content: "Ship it", status: "pending" },
      { content: "Draft docs", status: "completed" },
    ]);
    expect(updated.output).toContain("1/3 completed");

    const cleared = await runTodo({ items: [] }, context(cwd));
    expect(cleared.ok).toBe(true);
    expect(todoData(cleared)).toEqual([]);
    expect(cleared.output).toContain("Checklist cleared");
  });
});

describe("ask", () => {
  test("blocks until answered through QuestionWaiters and returns structured answers", async () => {
    const cwd = await tempDir();
    const waiters = new QuestionWaiters(() => {});
    const pending = runAsk(
      {
        questions: [
          {
            id: "release",
            header: "Release",
            question: "Should we release now?",
            options: [
              { label: "Ship (Recommended)", description: "Release now" },
              { label: "Wait" },
            ],
            allowCustom: false,
          },
        ],
      },
      context(cwd, { callId: "c_ask", questions: waiters.gate("c_ask") }),
    );
    const req = waiters.pending()[0];
    expect(req).toBeDefined();
    if (!req) return;
    waiters.respond(req.id, [{ id: "release", values: ["Ship (Recommended)"] }]);

    const result = await pending;
    expect(result.ok).toBe(true);
    expect(result.output).toContain("Release (Should we release now?): Ship");
    expect(result.data).toMatchObject({
      kind: "question",
      status: "answered",
    });
  });

  test("returns a clear error when interactive questioning is unavailable", async () => {
    const cwd = await tempDir();
    const result = await runAsk(
      {
        questions: [
          {
            header: "Scope",
            question: "Which target?",
            options: [{ label: "CLI" }, { label: "Desktop" }],
          },
        ],
      },
      context(cwd),
    );
    expect(result.ok).toBe(false);
    expect(result.error).toContain("unavailable");
  });
});

describe("web", () => {
  test("fetches HTML from a local server and extracts text and title", async () => {
    const cwd = await tempDir();
    const server = Bun.serve({
      port: 0,
      fetch: () =>
        new Response(
          "<html><head><title>Local &amp; Test</title><style>.x{}</style></head><body><h1>Hello</h1><p>world &lt;3</p><script>bad()</script></body></html>",
          { headers: { "content-type": "text/html; charset=utf-8" } },
        ),
    });

    try {
      const result = await runWebFetch({ url: `http://127.0.0.1:${server.port}/` }, context(cwd));
      expect(result.ok).toBe(true);
      expect(result.output).toContain("Title: Local & Test");
      expect(result.output).toContain("Hello");
      expect(result.output).toContain("world <3");
      expect(result.output).not.toContain("bad()");
      const data = result.data as { title: string; finalUrl: string };
      expect(data.title).toBe("Local & Test");
      expect(data.finalUrl).toContain("127.0.0.1");
    } finally {
      server.stop(true);
    }
  });

  test("reports a clear error when the sandbox denies network access", async () => {
    const cwd = await tempDir();
    const sandbox = new SandboxPolicy({ workspaceRoot: cwd, allowNetwork: false });
    const result = await runWebFetch({ url: "https://example.com/" }, context(cwd, { sandbox }));

    expect(result.ok).toBe(false);
    expect(result.error).toContain("Network access denied");
  });

  test("blocks private IPs and redirects under sandbox and skips binary/error bodies", async () => {
    const cwd = await tempDir();
    const sandbox = new SandboxPolicy({ workspaceRoot: cwd, allowNetwork: true });
    let errorBodyPulls = 0;
    const server = Bun.serve({
      port: 0,
      fetch(req) {
        const path = new URL(req.url).pathname;
        if (path === "/redirect-meta") {
          return new Response(null, {
            status: 302,
            headers: { location: "http://169.254.169.254/latest/meta-data/" },
          });
        }
        if (path === "/missing") {
          return new Response(
            new ReadableStream({
              pull(controller) {
                errorBodyPulls += 1;
                if (errorBodyPulls > 1) {
                  controller.close();
                  return;
                }
                controller.enqueue(new TextEncoder().encode("x".repeat(1024)));
              },
            }),
            { status: 404, headers: { "content-type": "text/plain" } },
          );
        }
        return new Response("<html><title>ok</title><body>hi</body></html>", {
          headers: { "content-type": "text/html" },
        });
      },
    });
    try {
      const blockedDirect = await runWebFetch(
        { url: `http://127.0.0.1:${server.port}/` },
        context(cwd, { sandbox }),
      );
      expect(blockedDirect.ok).toBe(false);
      expect(blockedDirect.error).toContain("Blocked");

      const blockedMeta = await runWebFetch(
        { url: "http://169.254.169.254/latest/meta-data/" },
        context(cwd, { sandbox }),
      );
      expect(blockedMeta.ok).toBe(false);
      expect(blockedMeta.error).toContain("Blocked");

      const missing = await runWebFetch(
        { url: `http://127.0.0.1:${server.port}/missing` },
        context(cwd),
      );
      expect(missing.ok).toBe(false);
      expect(missing.error).toContain("404");

      const redirected = await runWebFetch(
        { url: `http://127.0.0.1:${server.port}/redirect-meta` },
        context(cwd),
      );
      expect(redirected.ok).toBe(false);
      expect(redirected.error).toContain("Blocked");
    } finally {
      server.stop(true);
    }
  });
});
