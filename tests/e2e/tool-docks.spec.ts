import { mkdir, readdir } from "node:fs/promises";
import { join } from "node:path";
import { expect, test } from "@playwright/test";
import type { AgentEvent, AgentToolCall } from "../../ui/src/lib/types";
import { launchApp } from "./fixtures";
import { hiddenScreenshot } from "./hidden-screenshot";

test("renders TodoDock, QuestionDock, and structured ToolDetail views cleanly at 1480x940 and 1180x640", async () => {
  const harness = await launchApp({
    reply: "Готово.",
    models: {
      "e2e-model": {
        name: "E2E Mock",
        context: 131072,
        output: 4096,
        tools: true,
        reasoning: false,
      },
    },
  });
  const { app, page, cwd } = harness;
  const out = process.env.TOOL_DOCKS_SHOT_DIR || join(cwd, ".flecten/tool-docks-shots");
  await mkdir(out, { recursive: true });
  try {
    await page.emulateMedia({ reducedMotion: "reduce" });
    await app.evaluate(({ BrowserWindow }) =>
      BrowserWindow.getAllWindows()[0]?.setContentSize(1480, 940),
    );
    await page.setViewportSize({ width: 1480, height: 940 });
    await page.locator("#prompt").fill("Проверь новые инструменты");
    await page.locator("#prompt").press("Enter");
    await expect(page.locator(".run-check").first()).toBeVisible();
    for (const dismiss of await page.locator(".toast-dismiss").all()) await dismiss.click();

    const entries = await readdir(join(cwd, ".flecten/sessions"), { withFileTypes: true });
    const sessionId = entries.find((entry) => entry.isDirectory())?.name;
    if (!sessionId) throw new Error("No fixture session");

    const emit = async (events: AgentEvent[]) =>
      app.evaluate(({ BrowserWindow }, payload) => {
        const contents = BrowserWindow.getAllWindows()[0]?.webContents;
        for (const event of payload) contents?.send("agent:event", event);
      }, events);

    const todoCall: AgentToolCall = {
      id: "call-todo-1",
      name: "todo",
      args: {
        items: [
          { content: "Проанализировать архитектуру инструментов", status: "completed" },
          { content: "Реализовать QuestionDock и TodoDock", status: "in_progress" },
          { content: "Проверить верстку на двух разрешениях", status: "pending" },
        ],
      },
    };
    const patchCall: AgentToolCall = {
      id: "call-patch-1",
      name: "apply_patch",
      args: {
        patch:
          "*** Begin Patch\n*** Update File: src/tools/ask/run.ts\n*** Add File: shared/question.ts\n*** End Patch",
      },
    };
    const lspCall: AgentToolCall = {
      id: "call-lsp-1",
      name: "lsp",
      args: { op: "definition", path: "src/tools/ask/run.ts", symbol: "runAsk" },
    };

    await emit([
      {
        type: "session.started",
        sessionId,
        provider: "e2e",
        model: "e2e-model",
        prompt: "Обнови ask и todo",
      },
      { type: "turn.started", sessionId, turn: 1 },
      {
        type: "message.finished",
        sessionId,
        text: "",
        reasoning: "",
        toolCalls: [todoCall, lspCall, patchCall],
      },
      { type: "tool.started", sessionId, call: todoCall },
      {
        type: "tool.finished",
        sessionId,
        call: todoCall,
        result: {
          ok: true,
          output: "Checklist updated (1/3 completed)",
          data: {
            kind: "todo",
            items: [
              { content: "Проанализировать архитектуру инструментов", status: "completed" },
              { content: "Реализовать QuestionDock и TodoDock", status: "in_progress" },
              { content: "Проверить верстку на двух разрешениях", status: "pending" },
            ],
            stats: { total: 3, completed: 1, inProgress: 1, pending: 1, cancelled: 0 },
          },
          durationMs: 12,
        },
      },
      { type: "tool.started", sessionId, call: lspCall },
      {
        type: "tool.finished",
        sessionId,
        call: lspCall,
        result: {
          ok: true,
          output: "src/tools/ask/run.ts:18:1",
          data: {
            kind: "lsp",
            op: "definition",
            path: "src/tools/ask/run.ts",
            locations: [{ path: "src/tools/ask/run.ts", line: 18, column: 1 }],
          },
          durationMs: 42,
        },
      },
      { type: "tool.started", sessionId, call: patchCall },
      {
        type: "tool.finished",
        sessionId,
        call: patchCall,
        result: {
          ok: true,
          output: "Applied patch to 2 files",
          data: {
            kind: "patch",
            files: [
              { path: "src/tools/ask/run.ts", state: "M", add: 48, del: 12, hunks: [] },
              { path: "shared/question.ts", state: "A", add: 96, del: 0, hunks: [] },
            ],
          },
          durationMs: 68,
        },
      },
    ]);

    // 1. Verify TodoDock + expanded checklist + apply_patch structured detail
    await expect(page.locator(".todo-dock")).toBeVisible();
    await page.locator(".todo-bar").click();
    await expect(page.locator(".todo-list")).toBeVisible();

    const run = page.locator(".run").last();
    await run.locator(".run-summary").click();
    await run.locator("button.action", { hasText: "Применить патч" }).first().click();

    for (const [width, height] of [
      [1480, 940],
      [1180, 640],
    ] as const) {
      await app.evaluate(
        ({ BrowserWindow }, size) =>
          BrowserWindow.getAllWindows()[0]?.setContentSize(size[0] ?? 0, size[1] ?? 0),
        [width, height],
      );
      await page.setViewportSize({ width, height });
      await expect(page.locator(".todo-dock")).toBeVisible();
      expect(
        await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth),
      ).toBe(true);
      await hiddenScreenshot(harness, join(out, `todo-and-detail-${width}x${height}.png`));
    }

    // 2. Emit blocking ask -> QuestionDock cleanly supersedes TodoDock
    await emit([
      {
        type: "question.requested",
        sessionId,
        question: {
          id: "q_e2e_1",
          callId: "call-ask-1",
          createdAt: Date.now(),
          questions: [
            {
              id: "db",
              header: "Хранилище",
              question: "Какой движок использовать для локального индекса?",
              options: [
                {
                  label: "SQLite WAL (Recommended)",
                  description: "Быстро, надёжно, без внешних демонов.",
                },
                {
                  label: "JSONL + кэш в памяти",
                  description: "Минимальная сложность и читаемые файлы.",
                },
              ],
              allowCustom: true,
            },
            {
              id: "scope",
              header: "Охват",
              question: "Какие дополнительные проверки включить?",
              options: [
                { label: "Визуальные скриншоты", description: "1480x940 и 1180x640." },
                { label: "Юнит-тесты", description: "Быстрая проверка контрактов." },
              ],
              multiple: true,
              allowCustom: true,
            },
          ],
        },
      },
    ]);

    await expect(page.locator(".q-dock")).toBeVisible();
    await expect(page.locator(".q-rec")).toBeVisible();
    await expect(page.locator(".todo-dock")).toHaveCount(0);

    for (const [width, height] of [
      [1480, 940],
      [1180, 640],
    ] as const) {
      await app.evaluate(
        ({ BrowserWindow }, size) =>
          BrowserWindow.getAllWindows()[0]?.setContentSize(size[0] ?? 0, size[1] ?? 0),
        [width, height],
      );
      await page.setViewportSize({ width, height });
      await expect(page.locator(".q-dock")).toBeVisible();
      expect(
        await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth),
      ).toBe(true);
      await hiddenScreenshot(harness, join(out, `question-dock-${width}x${height}.png`));
    }

    // A pending question cannot capture the Enter key from outside its own controls.
    const settings = page.locator(".side-user button.user-settings");
    await settings.press("Enter");
    await expect(page.locator("dialog.settings-dialog")).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(page.locator(".q-counter")).toHaveText("1 / 2");

    const question = page.locator(".q-dock");
    const choices = question.getByRole("radio");
    await choices.first().focus();
    await page.keyboard.press("ArrowDown");
    await expect(choices.last()).toBeFocused();
    await expect(choices.first()).toHaveAttribute("aria-checked", "false");
    await page.keyboard.press("Enter");
    await expect(page.locator(".q-counter")).toHaveText("2 / 2");
    await expect(question.getByRole("checkbox").first()).toBeFocused();
    await hiddenScreenshot(harness, join(out, "question-step2-1180x640.png"));

    expect(harness.consoleErrors).toEqual([]);
  } finally {
    await harness.close();
  }
});
