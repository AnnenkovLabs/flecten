import { expect, test } from "bun:test";
import { stripCompactionToolCall } from "../../src/core/loop/page-compact";
import { type PageCommand, parsePageCommand } from "../../src/core/pages/control";
import { PageRuntime } from "../../src/core/pages/runtime";
import type { Message, ToolCall } from "../../src/core/types";

test("logical pages compact directly at logical-block boundaries without requiring context begin", async () => {
  const messages: Message[] = [{ role: "user", content: "Build authentication and a dashboard." }];
  const runtime = new PageRuntime(messages);
  expect(runtime.canFinish()).toBe(true);
  const work: ToolCall = { id: "work", name: "read", args: { path: "src/auth.ts" } };
  let index = 0;
  const call = async (args: PageCommand | Record<string, unknown>) => {
    const toolCall: ToolCall = { id: `context-${index++}`, name: "context", args };
    const result = await runtime.execute(args);
    messages.push(
      { role: "assistant", content: "", reasoning: "", toolCalls: [toolCall] },
      {
        role: "tool",
        name: "context",
        toolCallId: toolCall.id,
        content: result.output,
        ...(result.ok ? {} : { isError: true }),
      },
    );
    return result;
  };
  expect(runtime.guard([work])).toBeUndefined();
  const compact = {
    op: "compact" as const,
    summary: "Authentication ready.",
    evidence: ["Auth checks passed."],
    next: "Build the dashboard shell.",
  };
  expect(runtime.guard([work, { id: "compact", name: "context", args: compact }])).toContain(
    "alone",
  );
  expect(
    runtime.guard([
      { id: "crit", name: "criterion", args: { operation: "list" } },
      { id: "compact", name: "context", args: compact },
    ]),
  ).toBeUndefined();
  expect((await call(compact)).ok).toBe(true);
  const restored = new PageRuntime(structuredClone(messages));
  expect(restored.pending()).toBe(true);
  expect(restored.guard([work])).toContain("must be compacted");
  expect(restored.canFinish()).toBe(false);
  messages.splice(0, messages.length, {
    role: "user",
    content: "Authentication finished; build dashboard next.",
    contextSummary: {
      page: 1,
      fields: {
        changed: "auth",
        where: "src/auth.ts",
        rules: "preserve API",
        next: "dashboard",
        risks: "none",
      },
    },
  });
  expect(runtime.pending()).toBe(false);
  runtime.checkpointed();
  expect(runtime.canFinish()).toBe(true);
  expect(runtime.guard([work])).toBeUndefined();
  const implicitCompact = await call({
    summary: "Dashboard shell ready.",
    evidence: ["Shell checks passed."],
    next: "Done.",
  });
  expect(implicitCompact.ok).toBe(true);
});

test("an explicit blocker survives restart as a pending checkpoint without completing its objective", async () => {
  const activePage = { title: "Authentication", objective: "Connect the real identity provider." };
  const messages: Message[] = [
    {
      role: "user",
      content: "Continue authentication.",
      contextSummary: {
        page: 1,
        activePage,
        fields: {
          changed: "UI",
          where: "auth.ts",
          rules: "real provider",
          next: "connect",
          risks: "credentials missing",
        },
      },
    },
  ];
  const runtime = new PageRuntime(messages);
  const report = {
    summary: "Provider access is missing.",
    evidence: ["The required account has no credentials."],
    next: "Ask the user for provider access.",
  };
  const call: ToolCall = { id: "blocked", name: "context", args: { op: "block", ...report } };
  expect(runtime.guard([call, { id: "work", name: "read", args: {} }])).toContain("alone");
  const result = await runtime.execute(call.args);
  expect(result.ok).toBe(true);
  messages.push(
    { role: "assistant", content: "", reasoning: "", toolCalls: [call] },
    { role: "tool", name: "context", toolCallId: call.id, content: result.output },
  );
  const restored = new PageRuntime(structuredClone(messages));
  expect(restored.blocked()).toEqual(report);
  expect(restored.active()).toEqual(activePage);
  expect(restored.pending()).toBe(true);
  expect(restored.guard([{ id: "next", name: "read", args: {} }])).toContain("must be compacted");
  restored.checkpointed();
  expect(restored.canFinish()).toBe(false);
});

test("compact without inline report triggers in-context summarization and strips only the compaction call", async () => {
  expect(parsePageCommand({}).success).toBe(true);
  expect(parsePageCommand({ focus: "Keep auth paths" }).success).toBe(true);
  expect(parsePageCommand({ op: "compact" }).success).toBe(true);
  expect(
    parsePageCommand({ op: "compact", summary: "Only summary without evidence" }).success,
  ).toBe(false);

  const messages: Message[] = [{ role: "user", content: "Build feature" }];
  const runtime = new PageRuntime(messages);
  const result = await runtime.execute({ op: "compact", focus: "Keep auth paths" });
  expect(result.ok).toBe(true);
  expect(result.data).toEqual({ kind: "context_page_summarize", focus: "Keep auth paths" });

  // Solo compaction call removes both the assistant trigger turn and its tool result.
  const solo: Message[] = [
    { role: "user", content: "Build feature" },
    {
      role: "assistant",
      content: "Compacting now.",
      reasoning: "",
      toolCalls: [{ id: "cmp-1", name: "context", args: { op: "compact" } }],
    },
    { role: "tool", name: "context", toolCallId: "cmp-1", content: result.output },
  ];
  stripCompactionToolCall(solo, "cmp-1");
  expect(solo).toEqual([{ role: "user", content: "Build feature" }]);

  // Paired criterion + compaction keeps the criterion call and result while hiding compaction.
  const paired: Message[] = [
    { role: "user", content: "Build feature" },
    {
      role: "assistant",
      content: "",
      reasoning: "",
      toolCalls: [
        { id: "crit-1", name: "criterion", args: { operation: "list" } },
        { id: "cmp-2", name: "context", args: { op: "compact" } },
      ],
    },
    { role: "tool", name: "criterion", toolCallId: "crit-1", content: "1. Build feature" },
    { role: "tool", name: "context", toolCallId: "cmp-2", content: result.output },
  ];
  stripCompactionToolCall(paired, "cmp-2");
  expect(paired).toHaveLength(3);
  expect(paired[1]?.role === "assistant" && paired[1].toolCalls.map((c) => c.id)).toEqual([
    "crit-1",
  ]);
  expect(paired[2]?.role === "tool" && paired[2].toolCallId).toBe("crit-1");
});
