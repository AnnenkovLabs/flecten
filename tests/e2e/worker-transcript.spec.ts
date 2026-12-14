import { readdir } from "node:fs/promises";
import { join } from "node:path";
import { expect, test } from "@playwright/test";
import type { WorkerSessionEvent } from "../../ui/src/lib/agent-protocol";
import type { AgentEvent, AgentToolCall } from "../../ui/src/lib/types";
import { environmentProblem, launchApp } from "./fixtures";
import { hiddenScreenshot } from "./hidden-screenshot";

test("Worker thinking, tool streaming, and completion render seamlessly inside the unified Conversation RunGroup", async () => {
  test.skip(Boolean(environmentProblem()), environmentProblem());
  const h = await launchApp({ locale: "en", reply: "Ready for verification." });
  try {
    const { page, app } = h;
    await page.emulateMedia({ reducedMotion: "reduce" });
    await page.locator("#prompt").fill("Inspect the unified transcript");
    await page.locator("#prompt").press("Enter");
    await expect(page.locator("#pane-thread .run-check")).toBeVisible();
    const entries = await readdir(join(h.cwd, ".flecten/sessions"), { withFileTypes: true });
    const sessionId = entries.find((entry) => entry.isDirectory())?.name;
    if (!sessionId) throw new Error("No transcript fixture session");
    const workerId = `${sessionId}_worker`;
    const emit = (events: WorkerSessionEvent[]) =>
      app.evaluate(
        ({ BrowserWindow }, payload: AgentEvent[]) => {
          const contents = BrowserWindow.getAllWindows()[0]?.webContents;
          for (const event of payload) contents?.send("agent:event", event);
        },
        events.map((event) => ({ type: "worker.event" as const, sessionId, event })),
      );

    const conversation = page.locator("#pane-thread");
    const initialAnswers = await conversation.locator(".answer").count();
    const thinkingStart = Date.now();
    await page.clock.setFixedTime(thinkingStart);
    await emit([
      {
        type: "session.started",
        sessionId: workerId,
        provider: "e2e",
        model: "e2e-model",
        prompt: "Inspect the project and describe the result.",
      },
      { type: "turn.started", sessionId: workerId, turn: 1 },
      {
        type: "reasoning.delta",
        sessionId: workerId,
        text: "I will compare the current implementation with the project guidance before making changes.",
      },
    ]);

    await expect(page.getByRole("tab", { name: /^Worker activity/ })).toHaveCount(0);
    await expect(conversation.locator(".run-thinking-preview")).toContainText(
      "compare the current implementation",
    );
    await expect(conversation.locator(".live-run")).toContainText("Thinking");
    // Simulate a late tick. The step and the run should agree on whole seconds.
    await page.clock.setFixedTime(thinkingStart + 4_800);
    await expect(conversation.locator(".live-meta")).toHaveText("4 sec");
    await expect(conversation.locator(".run.is-live .run-title")).toHaveText("Working 4 sec");

    for (const [width, height] of [
      [1480, 940],
      [1180, 640],
    ] as const) {
      await app.evaluate(
        ({ BrowserWindow }, size) => {
          BrowserWindow.getAllWindows()[0]?.setContentSize(size.width, size.height);
        },
        { width, height },
      );
      await page.setViewportSize({ width, height });
      expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(
        true,
      );
      await hiddenScreenshot(
        h,
        test.info().outputPath(`conversation-worker-thinking-${width}.png`),
      );
    }

    await emit([
      {
        type: "tool_call.progress",
        sessionId: workerId,
        index: 0,
        name: "bash",
        delta: '{"command":"bun run check"}',
      },
    ]);
    await expect(conversation.locator(".live-run")).toContainText("Preparing a call");
    await expect(conversation.locator(".live-meta")).toHaveCount(0);
    await expect(conversation.locator(".calls")).toContainText("bun run check");

    const call: AgentToolCall = {
      id: "worker-ui-check",
      name: "bash",
      args: { command: "bun run check" },
    };
    await emit([
      {
        type: "message.finished",
        sessionId: workerId,
        text: "Internal summary draft.",
        reasoning:
          "I will compare the current implementation with the project guidance before making changes.",
        toolCalls: [call],
      },
      { type: "tool.started", sessionId: workerId, call },
      {
        type: "tool.output",
        sessionId: workerId,
        callId: call.id,
        text: "Type checking in progress...\n",
      },
    ]);

    await expect(conversation.locator(".live-run")).toContainText("Working");
    const liveAction = conversation.locator(".run").last().locator("button.action:visible");
    await expect(liveAction).toContainText("bun run check");
    await liveAction.click();
    await expect(conversation.locator(".run").last().locator(".detail")).toContainText(
      "Type checking in progress",
    );
    await expect(conversation.locator(".calls")).toHaveCount(0);

    await emit([
      {
        type: "tool.finished",
        sessionId: workerId,
        call,
        result: { ok: true, output: "No errors found.", durationMs: 3200 },
      },
      {
        type: "session.finished",
        sessionId: workerId,
        result: {
          sessionId: workerId,
          stopReason: "end",
          summary: "Internal completion report.",
          turns: 1,
          pass: true,
          usage: { input: 10, output: 20, cached: 0 },
        },
      },
    ]);
    await expect(conversation.locator(".live-run")).toHaveCount(0);
    await expect(conversation.locator(".run").last().locator(".run-check")).toBeVisible();
    // Internal Worker prose does not leak as a separate Answer bubble in Conversation.
    await expect(conversation.locator(".answer")).toHaveCount(initialAnswers);
    expect(h.consoleErrors).toEqual([]);
  } finally {
    await h.close();
  }
});
