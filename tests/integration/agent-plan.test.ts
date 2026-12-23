import { afterEach, beforeEach, expect, test } from "bun:test";
import { existsSync } from "node:fs";
import { readdir, readFile } from "node:fs/promises";
import { join } from "node:path";
import { type PlanAnswer, PlanDataSchema } from "../../shared/plan";
import { editSection, outline, splitTitle } from "../../src/app/agent/plan/document";
import type { Event } from "../../src/core/types";
import { shownPlan } from "../../ui/src/lib/plan-blocks";
import { fakeAgent, finished, type Step } from "../helpers/agent-app";

const fake = fakeAgent();
const { project, start, until } = fake;
beforeEach(fake.setUp);
afterEach(fake.tearDown);

const PLAN = "## Context\n\nAdd a file.\n\n## Steps\n\n1. Write a.txt.\n2. Write b.txt.";
const write: Step = { tool: "plan_write", args: { title: "Add a file", text: PLAN } };
const submit: Step = { tool: "plan_submit", args: {} };
const session = () => `s_${crypto.randomUUID()}`;

const questions = (events: readonly Event[]) =>
  events.flatMap((event) => (event.type === "question.requested" ? [event.question] : []));
const results = (events: readonly Event[]) =>
  events.flatMap((event) => {
    if (event.type !== "tool.finished") return [];
    const data = PlanDataSchema.safeParse(event.result.data);
    return data.success ? [data.data] : [];
  });

type App = Awaited<ReturnType<typeof start>>;

async function answer({ send, events }: App, sessionId: string, plan: PlanAnswer) {
  const before = questions(events).length;
  await until(() => questions(events).length >= Math.max(1, before));
  const question = questions(events).at(-1);
  await send("question.respond", {
    sessionId,
    id: question?.id,
    answers: [{ id: "plan", values: [plan.start ? "Start work" : "Change the plan"], plan }],
  });
}

test("a section is replaced, added at the end and removed", () => {
  const body = "## Context\n\nWhy.\n\n## Steps\n\nOne.\n\n### Detail\n\nDeep.\n\n## Checks\n\nRun.";
  const replaced = editSection(body, "Steps", "Two.");
  expect(replaced).toBe("## Context\n\nWhy.\n\n## Steps\n\nTwo.\n\n## Checks\n\nRun.");
  expect(editSection(body, "### Detail", "Other.")).toContain("### Detail\n\nOther.\n\n## Checks");
  expect(editSection(body, "Assumptions", "None.")).toEndWith("Run.\n\n## Assumptions\n\nNone.");
  expect(editSection(body, "Steps", "")).toBe("## Context\n\nWhy.\n\n## Checks\n\nRun.");
  expect(editSection(body, "Steps", "## Work\n\nAll.")).toContain("## Work\n\nAll.\n\n## Checks");
  // A heading inside a code block opens no section.
  const fenced = "## Steps\n\n```md\n## Checks\n```";
  expect(outline(fenced)).toBe("- Steps");
  expect(splitTitle("# Title\n\nText")).toEqual({ title: "Title", body: "Text" });
});

test("old plan_submit calls still show their plan", () => {
  expect(shownPlan({ title: "Old", plan: "1. Step." }, undefined, undefined)).toEqual({
    title: "Old",
    text: "1. Step.",
  });
  expect(PlanDataSchema.parse({ kind: "plan", status: "approved" }).status).toBe("approved");
});

test("nothing is submitted before a plan is written, and sections build the file", async () => {
  const repo = await project();
  const sessionId = session();
  const { app, events, send } = await start(repo);
  fake.script = [
    submit,
    write,
    { tool: "plan_write", args: { section: "Steps", text: "1. Write c.txt." } },
    { say: "<summary>Planned.</summary>" },
  ];
  await send("run", { sessionId, prompt: "Plan it." });
  await until(() => finished(events) >= 1);

  expect(fake.heard).toContain("There is no plan yet");
  expect(questions(events)).toHaveLength(0);
  const saved = await readFile(join(repo, ".flecten", "plans", `${sessionId}.md`), "utf8");
  expect(saved).toBe("# Add a file\n\n## Context\n\nAdd a file.\n\n## Steps\n\n1. Write c.txt.\n");
  await app.dispose();
}, 30_000);

test("comments reach the agent with their quotes, and the user's edit is what is approved", async () => {
  const repo = await project();
  const sessionId = session();
  const run = await start(repo);
  const { app, events, send } = run;
  fake.script = [
    write,
    submit,
    { tool: "plan_write", args: { section: "Steps", text: "1. Write a.txt only." } },
    submit,
    { say: "<summary>Built.</summary>" },
  ];
  await send("run", { sessionId, prompt: "Plan it." });
  await until(() => questions(events).length === 1);
  await answer(run, sessionId, {
    note: "Keep it small.",
    comments: [{ quote: "Write b.txt.", section: "Steps", comment: "Not needed." }],
  });
  await until(() => questions(events).length === 2);

  expect(fake.heard).toContain('Section \\"Steps\\"');
  expect(fake.heard).toContain("> Write b.txt.");
  expect(fake.heard).toContain("Not needed.");
  expect(fake.heard).toContain("Keep it small.");
  const second = questions(events)[1]?.questions[0]?.plan;
  // The last lines differ from the version that was commented on.
  expect(second?.changed?.length).toBeGreaterThan(0);

  await answer(run, sessionId, { start: "here", text: `${second?.text}\n2. Edited by hand.` });
  await until(() => finished(events) >= 1);

  expect(fake.heard).toContain("+2. Edited by hand.");
  const approved = results(events).at(-1);
  expect(approved?.status).toBe("approved");
  expect(await readFile(join(repo, approved?.path ?? ""), "utf8")).toContain("2. Edited by hand.");
  expect(events.filter((event) => event.type === "plan.changed").at(-1)).toMatchObject({
    active: false,
    approved: approved?.path,
  });
  await app.dispose();
}, 30_000);

test("plan mode outlives a restart while a plan waits", async () => {
  const repo = await project();
  const sessionId = session();
  const first = await start(repo);
  fake.script = [write, submit];
  await first.send("run", { sessionId, prompt: "Plan it." });
  await until(() => questions(first.events).length === 1);
  await first.app.dispose();

  const second = await start(repo);
  const { app, events, send } = second;
  fake.script = [
    { tool: "write", args: { path: "a.txt", content: "a\n" } },
    { tool: "bash", args: { command: "touch b.txt" } },
    { tool: "bash", args: { command: "ls && git status" } },
    submit,
    { tool: "write", args: { path: "a.txt", content: "a\n" } },
    { say: "<summary>Built.</summary>" },
  ];
  await send("run", { sessionId, prompt: "Go on." });
  await until(() => questions(events).length === 1);

  expect(existsSync(join(repo, "a.txt"))).toBe(false);
  expect(existsSync(join(repo, "b.txt"))).toBe(false);
  expect(fake.heard).toContain("a plan is being made");
  // The read-only command ran and listed the project.
  expect(fake.heard).toContain("README.md");
  expect(questions(events)[0]?.questions[0]?.plan?.text).toBe(PLAN);

  // The plain answer of a question still approves.
  await send("question.respond", {
    sessionId,
    id: questions(events)[0]?.id,
    answers: [{ id: "plan", values: ["Start work"] }],
  });
  await until(() => finished(events) >= 1);
  expect(await readFile(join(repo, "a.txt"), "utf8")).toBe("a\n");
  await app.dispose();
}, 30_000);

test("a clean start compacts the discussion, and compaction keeps the approved plan", async () => {
  const repo = await project();
  const sessionId = session();
  const run = await start(repo);
  const { app, events, send } = run;
  fake.script = [write, submit, { say: "<summary>Built.</summary>" }];
  await send("run", { sessionId, prompt: `Plan it. ${"Background detail. ".repeat(8_000)}` });
  await until(() => questions(events).length === 1);
  await answer(run, sessionId, { start: "clean" });
  await until(() => finished(events) >= 1);

  expect(events.some((event) => event.type === "context.compacted")).toBe(true);
  expect(fake.history).toContain("## Approved plan");
  expect(fake.history).toContain("2. Write b.txt.");
  expect((await readdir(join(repo, ".flecten", "plans"))).length).toBe(2);
  await app.dispose();

  // The journal remembers the approved plan for the next compaction.
  const again = await start(repo);
  fake.script = [{ say: "<summary>More.</summary>" }, { say: "<summary>After.</summary>" }];
  await again.send("run", { sessionId, prompt: `More. ${"Other detail. ".repeat(8_000)}` });
  await until(() => finished(again.events) >= 1);
  await again.send("context.compact", { sessionId });
  await again.send("run", { sessionId, prompt: "Continue." });
  await until(() => finished(again.events) >= 2);
  expect(again.events.some((event) => event.type === "context.compacted")).toBe(true);
  expect(fake.history).toContain("## Approved plan");
  await again.app.dispose();
}, 60_000);

test("work that moved to a new chat ends plan mode and carries no plan here", async () => {
  const repo = await project();
  const sessionId = session();
  const run = await start(repo);
  const { app, events, send } = run;
  fake.script = [write, submit, { say: "<summary>Moved.</summary>" }];
  await send("run", { sessionId, prompt: "Plan it." });
  await until(() => questions(events).length === 1);
  await answer(run, sessionId, { start: "chat", chatId: "s_other" });
  await until(() => finished(events) >= 1);

  expect(results(events).at(-1)).toMatchObject({ status: "moved", chatId: "s_other" });
  const changed = events.filter((event) => event.type === "plan.changed").at(-1);
  expect(changed).toMatchObject({ active: false });
  expect(changed).not.toHaveProperty("approved");
  await app.dispose();
}, 30_000);
