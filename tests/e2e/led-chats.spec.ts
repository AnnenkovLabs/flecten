import { mkdir } from "node:fs/promises";
import { join } from "node:path";
import { type ElectronApplication, expect, test } from "@playwright/test";
import { launchApp } from "./fixtures";
import { hiddenScreenshot } from "./hidden-screenshot";

const SIZES = [
  [1480, 940],
  [1180, 640],
] as const;

/** The core side is injected: chats are real, who started them arrives as events. */
function inject(app: ElectronApplication, events: unknown[]): Promise<void> {
  return app.evaluate(({ BrowserWindow }, payload) => {
    const contents = BrowserWindow.getAllWindows()[0]?.webContents;
    for (const event of payload) contents?.send("agent:event", event);
  }, events);
}

test("chats another chat started nest under it, fold and link back", async () => {
  const h = await launchApp({ reply: "Готово." });
  const out = process.env.LED_SHOTS ?? test.info().outputPath("shots");
  const shot = async (name: string) => {
    await mkdir(out, { recursive: true });
    for (const [width, height] of SIZES) {
      await h.page.setViewportSize({ width, height });
      await hiddenScreenshot(h, join(out, `${name}-${width}.png`));
    }
  };
  try {
    const { app, page } = h;
    await page.emulateMedia({ reducedMotion: "reduce" });
    await app.evaluate(({ BrowserWindow }) => {
      const contents = BrowserWindow.getAllWindows()[0]?.webContents;
      if (!contents) return;
      const send = contents.send.bind(contents);
      const ids: string[] = [];
      Object.assign(globalThis, { startedIds: ids });
      contents.send = (channel, ...args) => {
        const event = args[0] as { type?: string; sessionId?: string };
        if (event?.type === "session.started" && event.sessionId) ids.push(event.sessionId);
        send(channel, ...args);
      };
    });
    const titles = [
      "Старый разговор",
      "Обновить оплату",
      "Проверить вебхуки",
      "Переписать форму карты",
      "Найти мёртвый код",
    ] as const;
    const rows = page.locator(".project-tasks .task-row");
    for (const [index, title] of titles.entries()) {
      await page.keyboard.press("Control+n");
      const prompt = page.locator("#new-session-prompt, #prompt").first();
      await prompt.fill(title);
      await prompt.press("Enter");
      await expect(rows).toHaveCount(index + 1);
      await expect(page.locator(".project-tasks .task-status.done")).toHaveCount(index + 1);
    }
    const ids = await app.evaluate(() => [
      ...new Set((globalThis as unknown as { startedIds: string[] }).startedIds),
    ]);
    const [, lead, working, waiting, done] = ids as [string, string, string, string, string];
    const started = (sessionId: string, model: string) => ({
      type: "session.started",
      sessionId,
      provider: "e2e",
      model,
      continuation: true,
      actor: "agent",
      orchestrator: lead,
      startedBy: { chat: lead, model },
    });
    const state = (sessionId: string, approvals: unknown[]) => ({
      type: "session.state",
      sessionId,
      state: {
        sessionId,
        epoch: "999999999999999-99999999-led",
        revision: 1,
        phase: "running",
        running: true,
        interrupted: false,
        turns: 1,
        queue: [],
        approvals,
        jobs: [],
      },
    });
    await page.locator(".task-row", { hasText: titles[1] }).click();
    await expect(page.locator(".title-line h1")).toContainText(titles[1]);
    // Rows appear under a resting pointer, and the card of one would cover the conversation.
    await page.locator("#prompt").hover();
    await inject(app, [
      started(done, "google/gemini-3-pro"),
      {
        type: "session.finished",
        sessionId: done,
        result: { sessionId: done, pass: true, stopReason: "done", turns: 1, summary: "Готово." },
      },
      started(waiting, "anthropic/claude-sonnet-5-6"),
      state(waiting, [
        {
          id: "a1",
          action: "shell",
          tool: "bash",
          target: "bun test",
          reason: "shell",
          createdAt: Date.now(),
          expiresAt: Date.now() + 600_000,
        },
      ]),
      started(working, "openai/gpt-5.6-sol"),
      state(working, []),
    ]);

    const led = page.locator(".project-tasks .task.is-led");
    await expect(led).toHaveCount(3);
    const toggle = page.getByRole("button", { name: "Скрыть чаты: 3" });
    await expect(toggle).toHaveAttribute("aria-expanded", "true");
    await expect(page.locator(".toast-text", { hasText: titles[4] })).toHaveCount(0);
    await expect(rows.first()).toContainText(titles[1]);
    await expect(page.locator('.task-row[aria-current="page"]')).toContainText(titles[1]);

    await inject(app, [
      {
        type: "tool.started",
        sessionId: lead,
        call: {
          id: "call-chats",
          name: "chats",
          args: {
            operation: "start",
            title: titles[2],
            brief: "Проверь обработку **вебхуков** оплаты:\n\n- подпись\n- повторная доставка",
            model: "openai/gpt-5.6-sol",
          },
        },
      },
      {
        type: "tool.finished",
        sessionId: lead,
        call: {
          id: "call-chats",
          name: "chats",
          args: {
            operation: "start",
            title: titles[2],
            brief: "Проверь обработку **вебхуков** оплаты:\n\n- подпись\n- повторная доставка",
            model: "openai/gpt-5.6-sol",
          },
        },
        result: {
          ok: true,
          output: "Started",
          data: {
            kind: "chat",
            sessionId: working,
            title: titles[2],
            model: "openai/gpt-5.6-sol",
          },
        },
      },
    ]);
    const open = page.getByRole("button", { name: "Открыть чат" });
    if (!(await open.isVisible())) await page.locator(".run-summary").last().click();
    await expect(open).toBeVisible();
    await page.locator(".action", { hasText: "Запустил чат" }).click();
    await expect(page.locator(".action-detail strong", { hasText: "вебхуков" })).toBeVisible();
    await shot("led-expanded");

    await toggle.click();
    await expect(led).toHaveCount(0);
    const show = page.getByRole("button", { name: /Показать чаты: 3/ });
    await expect(show).toHaveAttribute("aria-expanded", "false");
    await shot("led-folded");
    await show.click();

    await page.locator(".task-row", { hasText: titles[4] }).click();
    await expect(page.locator(".title-line h1")).toContainText(titles[4]);
    await inject(app, [
      {
        type: "steer.applied",
        sessionId: done,
        text: "Проверь ещё папку с вебхуками.",
        actor: "agent",
        orchestrator: lead,
      },
    ]);
    const from = page.locator(".chat-message");
    const line = from.getByRole("button", { name: `Сообщение от ${titles[1]}` });
    await expect(from.getByText("Проверь ещё папку с вебхуками.")).toBeHidden();
    await line.click();
    await expect(from.getByText("Проверь ещё папку с вебхуками.")).toBeVisible();
    await shot("led-from");
    await from.getByRole("button", { name: "Открыть чат" }).click();
    await expect(page.locator('.task-row[aria-current="page"]')).toContainText(titles[1]);
    expect(h.consoleErrors).toEqual([]);
  } finally {
    await h.close();
  }
});
