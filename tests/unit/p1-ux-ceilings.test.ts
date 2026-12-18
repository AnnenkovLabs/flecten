import { describe, expect, test } from "bun:test";
import { z } from "zod";
import { formatSubagentReport } from "../../src/app/subagent-report";
import { startStreamIdleTimeout } from "../../src/core/loop/stream";
import { summaryOutputTokens } from "../../src/core/pages/writer";
import type { ModelProvider } from "../../src/providers/types";
import { TerminalManager } from "../../src/terminal/manager";
import { builtinTools } from "../../src/tools/builtin";
import { taskTool } from "../../src/tools/task/run";
import type { ToolContext } from "../../src/tools/types";
import { ReadTracker } from "../../src/tools/util/read-tracker";

describe("P1 UX ceilings regressions", () => {
  test("startStreamIdleTimeout resets on activity and rate-limit waits, aborting only on silence", async () => {
    const parent = new AbortController();
    const active = startStreamIdleTimeout(parent.signal, 400);
    try {
      for (let i = 0; i < 4; i += 1) {
        await Bun.sleep(115);
        active.touch();
      }
      expect(active.signal.aborted).toBe(false);
      expect(active.isTimedOut()).toBe(false);

      active.touch(1000);
      await Bun.sleep(450);
      expect(active.signal.aborted).toBe(false);
    } finally {
      active.done();
    }

    const silent = startStreamIdleTimeout(parent.signal, 25);
    try {
      await new Promise<void>((resolve) =>
        silent.signal.addEventListener("abort", () => resolve(), { once: true }),
      );
      expect(silent.signal.aborted).toBe(true);
      expect(silent.isTimedOut()).toBe(true);
    } finally {
      silent.done();
    }
  });

  test("task wait deadline follows the requested polling interval", () => {
    expect(taskTool.timeoutMs?.({ operation: "wait", timeoutMs: 15000 })).toBe(20000);
  });

  test("bash and jobs tool budgets honor configured bashTimeoutMs and jobWaitMs above 600s", () => {
    const tools = builtinTools();
    const bash = tools.find((tool) => tool.name === "bash");
    const jobs = tools.find((tool) => tool.name === "jobs");
    const terminals = new TerminalManager({ timeouts: { jobWaitMs: 1_200_000 } });
    const ctx: ToolContext = {
      sessionId: "s_p1",
      cwd: process.cwd(),
      signal: new AbortController().signal,
      logDir: "/tmp/flecten-p1",
      limits: {
        maxOutputBytes: 50_000,
        maxOutputLines: 2_000,
        bashTimeoutMs: 900_000,
        readLimitLines: 2_000,
      },
      reads: new ReadTracker(),
      terminals,
    };
    expect(bash?.timeoutMs?.({ command: "echo hi" }, ctx)).toBe(910_000);
    expect(bash?.timeoutMs?.({ op: "wait", id: "job-1" }, ctx)).toBe(1_210_000);
    expect(jobs?.timeoutMs?.({ op: "wait", id: "job-1" }, ctx)).toBe(1_210_000);
  });

  test("summaryOutputTokens reserves reasoning headroom while respecting model and window limits", () => {
    expect(summaryOutputTokens(32_768)).toBe(4_000);
    expect(summaryOutputTokens(32_768, "none")).toBe(4_000);
    expect(summaryOutputTokens(32_768, "high", 100_000)).toBe(20_384);
    expect(summaryOutputTokens(16_384, "high", 100_000)).toBe(16_384);
    expect(summaryOutputTokens(64_000, "max", 12_000)).toBe(12_000);
  });

  test("formatSubagentReport runs submit_report repair for unbounded subagent budgets", async () => {
    let seenMaxTokens = 0;
    const provider: ModelProvider = {
      id: "test",
      model: "test",
      async *stream(request) {
        seenMaxTokens = request.maxTokens;
        yield {
          type: "tool_call",
          id: "r1",
          name: "submit_report",
          args: { summary: "formatted summary" },
        };
        yield { type: "usage", input: 10, output: 5, cached: 0 };
        yield { type: "done", reason: "tool_use" };
      },
    };
    const schema = z.object({ summary: z.string().min(1) }).strict();
    const formatted = await formatSubagentReport({
      request: {
        spec: {
          id: "explore",
          name: "Explore",
          description: "Explore",
          systemPrompt: "Explore",
          allowedTools: ["read"],
          permissions: [],
          budget: {},
          resultSchema: schema,
        },
        systemPrompt: "Explore",
        messages: [{ role: "user", content: "Inspect" }],
        allowedTools: ["read"],
        permissions: [],
        budget: {},
        signal: new AbortController().signal,
      },
      result: {
        text: "unstructured text",
        usage: { input: 200_000, output: 10_000, cached: 0 },
        turns: 25,
      },
      provider,
      model: "test",
      history: [{ role: "user", content: "Inspect" }],
      maxTokens: 16_384,
      price: () => 0,
    });
    expect(formatted.error).toBeUndefined();
    expect(formatted.text).toBe(JSON.stringify({ summary: "formatted summary" }));
    expect(seenMaxTokens).toBe(16_384);
  });
});
