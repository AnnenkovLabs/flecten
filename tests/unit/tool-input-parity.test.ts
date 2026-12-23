import { expect, test } from "bun:test";
import { moduleInspection } from "../../src/app/module-inspection";
import { criterionTool, workerTool } from "../../src/app/worker-tool";
import { PageRuntime } from "../../src/core/pages/runtime";
import { strictSchema } from "../../src/providers/schema";
import { builtinTools } from "../../src/tools/builtin";
import { contextTool } from "../../src/tools/context/run";
import { ToolRegistry } from "../../src/tools/registry";
import { toolSearchTool } from "../../src/tools/tool-search";

const limits = {
  maxOutputBytes: 50_000,
  maxOutputLines: 2000,
  bashTimeoutMs: 10_000,
  readLimitLines: 2000,
};
const execute = async () => ({});
const tools = new ToolRegistry(
  [...builtinTools(), workerTool(execute), criterionTool(execute), contextTool],
  { limits },
);
// A registry only makes its own tool_search when something waits, so it gets one to check here.
const search = new ToolRegistry([{ ...toolSearchTool([], new Set(), new Set()), name: "search" }], {
  limits,
});
const prepare = (name: string, args: unknown) =>
  (name === "search" ? search : tools).prepare({ name, id: "test", args });

test("registry preserves compatible inputs before removing unknown fields", () => {
  expect(
    prepare("ask", { question: "Which?", options: ["A", "B"], isMultiSelect: true, isOther: false })
      .call?.args,
  ).toMatchObject({
    questions: [
      {
        question: "Which?",
        options: [{ label: "A" }, { label: "B" }],
        multiple: true,
        allowCustom: false,
      },
    ],
  });
  expect(
    prepare("update_plan", { plan: [{ step: "Inspect", status: "completed" }] }).call?.args,
  ).toEqual({ items: [{ content: "Inspect", status: "completed" }] });
  expect(prepare("todo", { op: "clear" }).call?.args).toEqual({ items: [] });
  expect(prepare("terminal", { op: "resize", cols: 90 }).call?.args).toEqual({
    op: "resize",
    cols: 90,
  });
  const candidate = {
    key: "context/host",
    topics: ["servers"],
    appliesWhen: "deploying",
    expiresAt: "2030-01-01T00:00:00Z",
  };
  expect(
    prepare("done", { summary: "Ready", evidence: ["passed"], memoryCandidates: [candidate] }).call
      ?.args,
  ).toMatchObject({ memoryCandidates: [candidate] });
});

test("registry combines single-object wrappers with aliases, nulls and type repair", () => {
  const wrapped = [{ file_path: "x.ts", limit: "5", offset: null }];
  for (const args of [wrapped, JSON.stringify(wrapped)]) {
    expect(prepare("read_file", args).call?.args).toEqual({ path: "x.ts", limit: 5 });
  }
  for (const args of [[], ["hello"], [...wrapped, ...wrapped]]) {
    expect(prepare("read", args).error?.data).toMatchObject({ errorKind: "invalid_args" });
  }
});

test("operation requirements are checked before execution", () => {
  const cases: [string, unknown, string][] = [
    ["context", { op: "begin", title: "Inspect" }, "objective"],
    ["context", { op: "read" }, "page"],
    ["context", { op: "complete", summary: "Ready" }, "evidence"],
    ["context", { op: "search", query: "test", limit: 201 }, "limit"],
    ["search", {}, "names"],
    ["worker", { operation: "start" }, "task"],
    ["criterion", { operation: "report", report: { criterionId: "x", status: "met" } }, "evidence"],
    [
      "criterion",
      { operation: "report", reports: [{ criterionId: "x", status: "blocked" }] },
      "reason",
    ],
    ["lsp", { op: "hover", path: "x.ts" }, "line"],
    [
      "bash",
      { command: "test", interactive: true, expectedOutputs: [{ path: "out.txt" }] },
      "expectedOutputs",
    ],
    ["web_fetch", { url: "file:///example" }, "url"],
  ];
  const errors = cases
    .map(([name, args, field]) => {
      const { error } = prepare(name, args);
      return error?.error?.includes(field) &&
        (error.data as { errorKind: string })?.errorKind === "invalid_args"
        ? undefined
        : { name, args, field };
    })
    .filter(Boolean);
  expect(errors).toEqual([]);
});

test("page guard preserves useful details and valid compact shortcuts", () => {
  const guard = new PageRuntime([]).guard([{ name: "context", id: "c", args: { op: "begin" } }]);
  expect(guard).toContain("title");
  expect(guard).toContain("objective");
  expect(prepare("compact", { focus: "next" }).call?.args).toEqual({
    op: "compact",
    focus: "next",
  });
  expect(
    prepare("context", { op: "complete", summary: "ok", next: "done", evidence: "passed" }).call
      ?.args,
  ).toMatchObject({ evidence: ["passed"] });
  expect(prepare("search", { names: "demo" }).call?.args).toEqual({ names: ["demo"] });
  expect(prepare("worker", { operation: "start", brief: "Deliver it" }).call?.args).toMatchObject({
    task: "Deliver it",
  });
  expect(prepare("lsp", { op: "hover", symbol: "main", path: "x.ts" }).call).toBeDefined();
});

test("strict module inspection accepts null placeholders for unrelated operations", () => {
  const base = tools.get("read");
  if (!base) throw new Error("missing fixture");
  const module = moduleInspection({ ...base, name: "module" });
  const { schema, strict } = strictSchema(module.parameters);
  expect(strict).toBe(true);
  const args = Object.fromEntries(
    (schema.required as string[]).map((field) => [field, field === "operation" ? "list" : null]),
  );
  expect(
    new ToolRegistry([module], { limits }).prepare({ name: "module", id: "m", args }).call?.args,
  ).toEqual({ operation: "list" });
});

test("questions retain stringified options and flags, default fields accept nulls", () => {
  expect(
    prepare("ask", {
      questions: [{ question: "Pick", options: '["One","Two"]', multiple: "true" }],
    }).call?.args,
  ).toMatchObject({
    questions: [{ options: [{ label: "One" }, { label: "Two" }], multiple: true }],
  });
  expect(tools.get("glob")?.parameters.required).not.toContain("pattern");
  expect(prepare("glob", { pattern: null }).call?.args).toEqual({ pattern: "*" });
  expect(prepare("todo", { items: [{ content: "test", status: null }] }).call?.args).toEqual({
    items: [{ content: "test", status: "pending" }],
  });
});

test("hidden compatibility fields stay validated and cannot turn a remote job into a local command", () => {
  const remote = { host: "fixture", cwd: "/project" };
  const argv = ["fixture"];
  expect(prepare("bash", { op: "submit", remote, argv }).call?.args).toMatchObject({
    remote,
    argv,
  });
  expect(prepare("bash", { command: "fixture", remote, argv }).error?.data).toMatchObject({
    errorKind: "invalid_args",
  });
  expect(prepare("bash", { op: "submit", remote, argv: [] }).error?.data).toMatchObject({
    errorKind: "invalid_args",
  });
});
