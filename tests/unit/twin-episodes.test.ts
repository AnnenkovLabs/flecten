import { expect, test } from "bun:test";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { buildObserveMessage } from "../../src/app/twin-factory";
import { TwinRecorder } from "../../src/app/twin-recorder";
import { recordedSteps, workSummary } from "../../src/twin/episodes";
import { readSession, type SourceDiscovery } from "../../src/twin/sources";

const edit = (path: string, from: string, to: string) => ({
  type: "tool_use",
  id: path,
  name: "edit",
  input: { path, oldString: from, newString: to },
});
const assistant = (...content: unknown[]) => ({
  type: "message",
  message: { role: "assistant", content },
});
const user = (text: string) => ({
  type: "message",
  message: { role: "user", content: [{ type: "text", text }] },
  meta: { source: "user" },
});

test("A calm edit is learned with the work it corrected and what came of it", async () => {
  const folder = await mkdtemp(join(tmpdir(), "twin-episodes-"));
  const path = join(folder, "session.jsonl");
  try {
    await Bun.write(
      path,
      [
        user("сделай ночной режим"),
        assistant(edit("night.css", "", "background: #101010"), { type: "text", text: "Готово." }),
        user("светлее"),
        assistant(edit("night.css", "#101010", "#1c1c1c")),
        user("светлее"),
        assistant({ type: "text", text: "Сделал #2a2a2a." }),
      ]
        .map((line) => JSON.stringify(line))
        .join("\n"),
    );
    const source = { source: { id: "commandcode" } } as SourceDiscovery;
    const messages = await readSession(
      source,
      { path, modified: 0, sessionId: "s" },
      [],
      new AbortController().signal,
    );
    expect(messages.map((item) => item.text)).toEqual([
      "сделай ночной режим",
      "светлее",
      "светлее",
    ]);
    expect(messages[0]?.before).toBeUndefined();
    expect(messages[1]?.before).toContain("background: #101010");
    expect(messages[1]?.precedingAssistant).toBe("Готово.");
    expect(messages[1]?.after).toContain("#1c1c1c");
    expect(messages[2]?.after).toContain("Сделал #2a2a2a.");
    // The same word about different work is a different case, not a duplicate.
    expect(messages[1]?.digest).not.toBe(messages[2]?.digest);
  } finally {
    await rm(folder, { recursive: true, force: true });
  }
});

test("Steps are read from every supported record shape and nothing else", () => {
  const call = { name: "bash", args: { command: "ls" } };
  expect(recordedSteps("flecten", { event: { type: "tool.finished", call } })).toEqual([
    "bash: command=ls",
  ]);
  expect(
    recordedSteps("flecten", {
      event: { type: "worker.event", event: { type: "tool.finished", call } },
    }),
  ).toEqual(["bash: command=ls"]);
  expect(
    recordedSteps("codex", {
      type: "response_item",
      payload: { type: "function_call", name: "shell", arguments: '{"command":"ls"}' },
    }),
  ).toEqual(["shell: command=ls"]);
  expect(
    recordedSteps("omp", {
      message: {
        role: "assistant",
        content: [{ type: "toolCall", name: "bash", arguments: { command: "ls" } }],
      },
    }),
  ).toEqual(["bash: command=ls"]);
  expect(recordedSteps("claude", user("ls"))).toEqual([]);
});

test("A long stretch keeps its end and says how much it left out", () => {
  const steps = Array.from({ length: 90 }, (_, index) => `step ${index}`);
  const summary = workSummary(steps);
  expect(summary.startsWith("(50 earlier steps)")).toBe(true);
  expect(summary.endsWith("step 89")).toBe(true);
  expect(workSummary([])).toBe("");
});

test("Live words open an episode with the work before them and close it with the work after", () => {
  const recorder = new TwinRecorder();
  expect(recorder.human("s", "сделай подсветку")).toEqual([]);
  recorder.step("edit", { path: "led.ts", newString: "brightness: 40" });
  recorder.reply("Включил подсветку.");
  expect(recorder.finish()).toMatchObject([
    { text: "сделай подсветку", after: expect.stringContaining("brightness: 40") },
  ]);
  expect(recorder.finish()).toEqual([]);
  recorder.human("s", "ярче");
  recorder.step("edit", { path: "led.ts", newString: "brightness: 70" });
  expect(recorder.human("s", "ещё")).toMatchObject([
    {
      text: "ярче",
      before: expect.stringContaining("brightness: 40"),
      precedingAssistant: "Включил подсветку.",
      after: expect.stringContaining("brightness: 70"),
    },
  ]);
});

test("A picked option counts as taste, with the options it beat", () => {
  const recorder = new TwinRecorder();
  recorder.human("s", "сделай меню");
  recorder.asked({
    id: "q",
    createdAt: 0,
    questions: [
      {
        id: "style",
        header: "Style",
        question: "Which layout?",
        options: [{ label: "Tabs" }, { label: "Sidebar" }],
      },
    ],
  });
  recorder.answered("s", {
    id: "q",
    status: "answered",
    answers: [{ id: "style", values: ["Sidebar"] }],
  });
  expect(recorder.finish()[0]?.text).toBe("Asked: Which layout?\nI chose: Sidebar\nOver: Tabs");
});

test("One short word means something only after work", () => {
  const build = (fields: object) =>
    buildObserveMessage({ sessionId: "s", text: "ужас", ...fields }, [], []);
  expect(build({})).toBeUndefined();
  expect(build({ before: "edit: path=a.css" })?.message.text).toBe("ужас");
});
