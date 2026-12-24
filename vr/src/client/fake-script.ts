import type { Wire } from "./types";

/** A whole session as the daemon would send it: greeting, work, approval, question, diff, tests, answer. */
export type Step =
  | { wait: number; message: Wire }
  | { until: "run" | "approval.respond" | "question.respond" };

const say = (text: string): Step[] => [
  ...text.split(" ").map((word, index) => ({
    wait: 45,
    message: { type: "message.delta", text: index === 0 ? word : ` ${word}` },
  })),
  { wait: 60, message: { type: "message.finished", text, toolCalls: [{}] } },
];
const inner = (wait: number, event: Record<string, unknown>): Step => ({
  wait,
  message: { type: "worker.event", event: { sessionId: "w", ...event } },
});
const tool = (
  id: string,
  name: string,
  args: Record<string, unknown>,
  ok = true,
  data: unknown = {},
  ms = 900,
): Step[] => [
  inner(200, { type: "tool.started", call: { id, name, args } }),
  inner(ms, { type: "tool.finished", call: { id, name, args }, result: { ok, data } }),
];

const HUNK = (old: string[], next: string[]) => ({
  lines: [
    { kind: "ctx", text: "export async function pay(order: Order) {" },
    ...old.map((text) => ({ kind: "del", text })),
    ...next.map((text) => ({ kind: "add", text })),
    { kind: "ctx", text: "  return receipt(order);" },
    { kind: "ctx", text: "}" },
  ],
});
const CHECKOUT = {
  kind: "file",
  path: "src/shop/checkout.ts",
  add: 3,
  del: 1,
  hunks: [
    HUNK(
      ["  const answer = await bank.charge(order);"],
      [
        "  const answer = await withTimeout(",
        "    bank.charge(order), 2000);",
        "  queue.later(order, answer);",
      ],
    ),
  ],
};

export const SCRIPT: readonly Step[] = [
  { wait: 500, message: { type: "session.started", prompt: "hello", internal: true } },
  ...say("Hi. The shop is open on your computer."),
  { wait: 100, message: { type: "session.finished", result: { pass: true, stopReason: "done" } } },
  { until: "run" },
  {
    wait: 300,
    message: { type: "session.started", prompt: "The payment page hangs, make it fast" },
  },
  ...say("I will look at why the payment page waits."),
  inner(100, { type: "session.started", prompt: "brief" }),
  ...tool("t1", "read", { path: "src/shop/checkout.ts" }),
  ...tool("t2", "grep", { pattern: "charge" }),
  { wait: 200, message: { type: "subagent.started", subagent: { id: "a1", name: "Milo" } } },
  inner(400, {
    type: "approval.requested",
    approval: {
      id: "ap1",
      action: "shell",
      tool: "bash",
      target: "rm -rf dist && bun install",
      risks: [{ label: "Deletes files that cannot be restored" }],
    },
  }),
  { until: "approval.respond" },
  inner(100, { type: "approval.resolved", id: "ap1" }),
  ...tool("t3", "bash", { command: "rm -rf dist && bun install" }),
  inner(300, {
    type: "question.requested",
    question: {
      id: "q1",
      createdAt: 0,
      questions: [
        {
          id: "a",
          header: "Bank",
          question: "The bank can take 2 seconds. Should the customer wait for it?",
          options: [
            { label: "No, confirm later (recommended)" },
            { label: "Yes, wait for the bank" },
          ],
        },
      ],
    },
  }),
  { until: "question.respond" },
  inner(100, {
    type: "question.resolved",
    resolution: { id: "q1", status: "answered", answers: [] },
  }),
  ...tool("t4", "edit", { path: "src/shop/checkout.ts" }, true, CHECKOUT),
  ...tool("t5", "bash", { command: "bun test", verification: true }, false, {}, 1400),
  ...tool("t6", "edit", { path: "src/shop/queue.ts" }, true, {
    kind: "file",
    path: "src/shop/queue.ts",
    add: 2,
    del: 0,
    hunks: [HUNK([], ["  export const later = (o: Order) =>", "    jobs.push(o.id);"])],
  }),
  ...tool("t7", "bash", { command: "bun test", verification: true }, true, {}, 1200),
  inner(100, { type: "session.finished", result: { pass: true, stopReason: "done" } }),
  { wait: 100, message: { type: "subagent.finished", id: "a1" } },
  { wait: 300, message: { type: "message.delta", text: "Payment no longer waits for the bank. " } },
  {
    wait: 700,
    message: {
      type: "message.delta",
      text: "The page answers in 0.1 seconds, and all tests pass.",
    },
  },
  {
    wait: 100,
    message: {
      type: "message.finished",
      text: "Payment no longer waits for the bank. The page answers in 0.1 seconds, and all tests pass.",
      toolCalls: [],
    },
  },
  { wait: 100, message: { type: "session.finished", result: { pass: true, stopReason: "done" } } },
];
