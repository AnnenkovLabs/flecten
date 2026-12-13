import { readdir } from "node:fs/promises";
import { join } from "node:path";
import { expect, test } from "@playwright/test";
import type { TaskProgress } from "../../shared/task-progress";
import type { AgentEvent } from "../../ui/src/lib/types";
import { launchApp } from "./fixtures";
import { hiddenScreenshot } from "./hidden-screenshot";

test("task progress follows the live chat, waits, then settles after review", async () => {
  const harness = await launchApp({
    reply: "В README три раздела. Сохраню заголовки, ссылки и команды в исходном виде.",
    delayMs: 650,
  });
  const { app, page, cwd } = harness;
  const out = process.env.PROGRESS_SHOT_DIR;
  const shot = async (name: string) => {
    if (!out) return;
    await page.locator(".todo-dock").evaluate(async (node) => {
      await Promise.allSettled(
        node.getAnimations({ subtree: true }).map((animation) => animation.finished),
      );
    });
    await hiddenScreenshot(harness, join(out, `${name}.png`));
  };
  const resize = async (width: number, height: number) => {
    await app.evaluate(
      ({ BrowserWindow }, size) =>
        BrowserWindow.getAllWindows()[0]?.setContentSize(size.width, size.height),
      { width, height },
    );
    await page.setViewportSize({ width, height });
  };
  try {
    await resize(1480, 940);
    const prompt = page.locator("#prompt");
    const bar = page.locator(".todo-dock [role=progressbar]");
    const inspect = page.locator(".todo-dock .inspect");
    const tip = page.locator(".todo-dock [role=tooltip]");
    await prompt.fill("Посмотри README.md и предложи, как подготовить перевод.");
    await prompt.press("Enter");
    await expect(bar).toBeVisible();
    await expect(page.locator(".run-check").first()).toBeVisible();
    await expect(bar).toBeHidden();
    const sessions = await readdir(join(cwd, ".flecten/sessions"), { withFileTypes: true });
    const sessionId = sessions.find((entry) => entry.isDirectory())?.name;
    if (!sessionId) throw new Error("No fixture session");
    const emit = (events: AgentEvent[]) =>
      app.evaluate(({ BrowserWindow }, payload) => {
        const contents = BrowserWindow.getAllWindows()[0]?.webContents;
        for (const event of payload) contents?.send("agent:event", event);
      }, events);

    const at = Date.now();
    const base: TaskProgress = {
      taskId: "translation",
      revision: 1,
      status: "running",
      phase: "working",
      basis: "model",
      rounds: 4,
      check: "absent",
      reviewed: false,
      value: 0.42,
      confirmed: 0,
      at,
      startedAt: at,
      activeMs: 73100,
      detail: { unit: "rounds", done: 4 },
    };
    const update = (changes: Partial<TaskProgress>): AgentEvent => ({
      type: "task.progress",
      sessionId,
      progress: { ...base, ...changes },
    });
    await emit([
      {
        type: "session.started",
        sessionId,
        provider: "e2e",
        model: "e2e-model",
        prompt: "Переведи на украинский и проверь терминологию.",
      },
      { type: "turn.started", sessionId, turn: 1 },
      update({ drift: { ceiling: 0.5, tauMs: 1500 } }),
    ]);
    await expect(bar).toBeVisible();
    await expect
      .poll(async () => Number(await bar.getAttribute("aria-valuenow")))
      .toBeGreaterThan(42);
    await inspect.hover();
    await expect(tip).toContainText("Оценка агента");
    await expect(tip).not.toContainText("До проверки");
    await page.keyboard.press("Escape");
    await expect(tip).toBeHidden();
    await page.mouse.move(10, 10);
    await emit([
      update({
        revision: 2,
        basis: "criteria",
        detail: { unit: "criteria", done: 3, total: 5 },
        step: "Сверяю терминологию",
        value: 0.68,
        confirmed: 0.51,
        eta: { lowMs: 39000, highMs: 78000 },
        at: Date.now(),
      }),
    ]);
    await expect(bar).toHaveAttribute("aria-valuenow", "68");
    await expect
      .poll(() =>
        bar
          .locator("span")
          .evaluate((node) =>
            Math.round(
              100 * (1 + new DOMMatrix(getComputedStyle(node).transform).m41 / node.clientWidth),
            ),
          ),
      )
      .toBe(68);
    await shot("progress");
    await inspect.focus();
    await expect(tip).toContainText("До проверки");
    await shot("progress-details");
    await page.keyboard.press("Escape");
    const dialog = page.locator("dialog.settings-dialog");
    const toggle = dialog.getByRole("checkbox", { name: "Индикатор прогресса" });
    const openAppearance = async () => {
      await page.getByRole("button", { name: "Настройки", exact: true }).click();
      await expect(dialog).toHaveAttribute("aria-busy", "false");
      await dialog.getByRole("button", { name: "Внешний вид", exact: true }).click();
    };
    const close = dialog.getByRole("button", { name: "Закрыть", exact: true });
    await openAppearance();
    await expect(toggle).toBeChecked();
    await dialog.getByText("Индикатор прогресса", { exact: true }).click();
    await expect(toggle).not.toBeChecked();
    if (out) await hiddenScreenshot(harness, join(out, "appearance-progress.png"));
    await close.click();
    await expect(bar).toHaveCount(0);
    const modes = page.getByRole("group", { name: "Режим работы" });
    await modes.getByRole("button", { name: "IDE", exact: true }).click();
    await expect(page.locator("#ide-agent")).toBeVisible();
    await expect(page.locator("#ide-agent .track")).toHaveCount(0);
    await modes.getByRole("button", { name: "Агент", exact: true }).click();
    await openAppearance();
    await dialog.getByRole("button", { name: "Сбросить всё", exact: true }).click();
    await expect(toggle).toBeChecked();
    await close.click();
    await expect(bar).toHaveAttribute("aria-valuenow", "68");
    await modes.getByRole("button", { name: "IDE", exact: true }).click();
    await expect(page.locator("#ide-agent .track")).toHaveAttribute("aria-valuenow", "68");
    await shot("progress-ide");
    await modes.getByRole("button", { name: "Агент", exact: true }).click();
    await resize(1180, 640);
    await page.emulateMedia({ reducedMotion: "reduce" });
    await emit([
      update({
        revision: 3,
        status: "waiting",
        value: 0.68,
        attention: { kind: "question", since: at },
      }),
    ]);
    await expect(inspect).toContainText("Ожидает вашего ответа");
    await expect(page.locator(".meter.attention")).toBeVisible();
    await expect(bar).toHaveAttribute("aria-valuenow", "68");
    for (const side of ["left", "right"] as const) {
      const position = await bar.evaluate((node, edge) => node.getBoundingClientRect()[edge], side);
      const composer = await page
        .locator(".composer")
        .evaluate((node, edge) => node.getBoundingClientRect()[edge], side);
      expect(Math.abs(position - composer)).toBeLessThanOrEqual(1);
    }
    await shot("progress-wait");
    await emit([
      update({
        revision: 4,
        value: 0.95,
        phase: "reviewing",
        basis: "review",
        check: "passed",
        detail: { unit: "gates", done: 1, total: 2 },
      }),
    ]);
    await inspect.click();
    await expect(tip).toContainText("Проверка Twin");
    await expect(tip).toContainText("Нет подтверждения");
    await shot("progress-review");
    await prompt.click();
    await expect(tip).toBeHidden();
    await emit([
      update({
        revision: 5,
        status: "complete",
        value: 1,
        confirmed: 1,
        reviewed: true,
        phase: "reviewing",
        basis: "review",
        check: "passed",
        detail: { unit: "gates", done: 2, total: 2 },
      }),
    ]);
    await expect(bar).toHaveAttribute("aria-valuenow", "100");
    await expect(inspect).toContainText("Результат проверен");
    await shot("progress-complete");
    await expect(bar).toBeHidden();
    expect(harness.consoleErrors).toEqual([]);
  } finally {
    await harness.close();
  }
});
