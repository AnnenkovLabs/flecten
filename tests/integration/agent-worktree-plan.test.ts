import { afterEach, beforeEach, expect, test } from "bun:test";
import { existsSync } from "node:fs";
import { readFile, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { fakeAgent, finished } from "../helpers/agent-app";
import { git } from "../helpers/review";

const fake = fakeAgent();
const { dirs, project, start, until } = fake;
beforeEach(fake.setUp);
afterEach(fake.tearDown);

test("a chat that enters a worktree continues there by itself, and never drops work unasked", async () => {
  const repo = await project();
  const { app, events, send } = await start(repo);
  const sessionId = `s_${crypto.randomUUID()}`;
  fake.script = [
    // A rare tool answers its first call with its parameters and runs on the second.
    { tool: "worktree_enter", args: {} },
    { tool: "worktree_enter", args: {} },
    // A write before the turn ends is held back, so nothing lands in the old folder.
    { tool: "write", args: { path: "early.txt", content: "too soon\n" } },
    { say: "<summary>Moving.</summary>" },
    { tool: "write", args: { path: "made.txt", content: "in the copy\n" } },
    { say: "<summary>Written.</summary>" },
  ];

  await send("run", { sessionId, prompt: "Work in a worktree." });
  await until(() => finished(events) >= 2);

  const { sandboxes } = (await send("sandboxes.list", {})) as {
    sandboxes: { id: string; path: string }[];
  };
  const copy = sandboxes[0];
  expect(sandboxes).toHaveLength(1);
  expect(await readFile(join(copy?.path ?? "", "made.txt"), "utf8")).toBe("in the copy\n");
  expect(existsSync(join(repo, "made.txt"))).toBe(false);
  expect(existsSync(join(repo, "early.txt"))).toBe(false);
  expect(fake.heard).toContain("moving to another folder");
  // The run that goes on is told where it is now, in its own instructions.
  expect(fake.instructions).toContain(`Working directory: ${copy?.path}`);

  const refusal = await send("sandboxes.leave", { sessionId, action: "remove" }).catch(
    (error: Error) => error.message,
  );
  expect(refusal).toContain("made.txt");
  expect(existsSync(copy?.path ?? "")).toBe(true);

  await send("sandboxes.leave", { sessionId, action: "remove", discardChanges: true });
  expect(existsSync(copy?.path ?? "")).toBe(false);
  await app.dispose();
}, 30_000);

test("a worktree of the user is entered and left, never removed", async () => {
  const repo = await project();
  const own = `${repo}-own`;
  dirs.push(own);
  git(repo, ["worktree", "add", "-q", "-b", "mine", own]);
  const { app, send } = await start(repo);
  const sessionId = `s_${crypto.randomUUID()}`;

  const entered = (await send("sandboxes.enter", { sessionId, path: own })) as {
    when: string;
    sandbox: { id: string; branch: string };
  };
  expect(entered).toMatchObject({ when: "now", sandbox: { branch: "mine" } });
  await writeFile(join(own, "note.txt"), "keep me\n");

  await expect(send("sandboxes.leave", { sessionId, action: "remove" })).rejects.toThrow(
    "your own worktree",
  );
  await send("sandboxes.leave", { sessionId, action: "keep" });
  await send("sandboxes.remove", { id: entered.sandbox.id });
  expect(await readFile(join(own, "note.txt"), "utf8")).toBe("keep me\n");
  expect(git(repo, ["branch", "--list", "mine"])).toContain("mine");
  await app.dispose();
}, 30_000);

test("a batch_exec script starts a subagent and gets its report", async () => {
  const repo = await project();
  const { app, events, send } = await start(repo);
  const sessionId = `s_${crypto.randomUUID()}`;
  const code =
    'const one = await callTool("task", { agent: "explore", prompt: "Find the readme." }); return one.output;';
  const report = JSON.stringify({
    summary: "REPORT-FROM-SUBAGENT",
    files: [],
    findings: [],
    openQuestions: [],
  });
  fake.script = [
    { tool: "batch_exec", args: { code } },
    // The subagent's only turn.
    { say: report },
    { say: "<summary>Got it.</summary>" },
  ];
  await send("run", { sessionId, prompt: "Ask a subagent." });
  await until(() => finished(events) >= 1);

  // The subagent is announced like any other, and the script got its report.
  expect(events.some((event) => event.type === "subagent.started")).toBe(true);
  const done = events.find((event) => event.type === "tool.finished");
  expect(done?.type === "tool.finished" && done.result.output).toContain("REPORT-FROM-SUBAGENT");
  await app.dispose();
}, 30_000);
