import { mkdir, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { expect, type Page, test } from "@playwright/test";
import type { AgentEvent } from "../../ui/src/lib/types";
import { environmentProblem, launchApp } from "./fixtures";

async function seedHistory(cwd: string, count = 400): Promise<void> {
  const sessionId = "s_virtual_history";
  const ts = new Date().toISOString();
  const events: AgentEvent[] = [];
  for (let index = 0; index < count; index += 1) {
    const marker = String(index).padStart(4, "0");
    events.push(
      {
        type: "session.started",
        sessionId,
        provider: "e2e",
        model: "e2e-model",
        prompt: index === 0 ? "Virtualized history" : `Review record ${marker}`,
      },
      {
        type: "message.finished",
        sessionId,
        text: `UNIQUE_ARCHIVE_${marker}\n\n${"Measured history content. ".repeat((index % 6) + 1)}`,
        reasoning: "",
        toolCalls: [],
      },
      {
        type: "session.finished",
        sessionId,
        result: {
          sessionId,
          pass: false,
          stopReason: "end",
          summary: "",
          turns: 1,
          usage: { input: 0, output: 0, cached: 0 },
        },
      },
    );
  }
  const root = join(cwd, ".flecten", "sessions");
  await mkdir(join(root, sessionId), { recursive: true });
  await writeFile(
    join(root, sessionId, "events.jsonl"),
    `${events.map((event, seq) => JSON.stringify({ seq: seq + 1, ts, schemaVersion: 1, sessionId, event })).join("\n")}\n`,
  );
  await writeFile(
    join(root, "index.json"),
    JSON.stringify({
      version: 2,
      sessions: [
        {
          id: sessionId,
          title: "Virtualized history",
          project: cwd,
          createdAt: ts,
          updatedAt: ts,
          stopReason: "end",
          messageCount: count * 2,
          lastPrompt: `Review record ${String(count - 1).padStart(4, "0")}`,
        },
      ],
    }),
  );
}

async function anchor(page: Page): Promise<{ id: string; top: number }> {
  return page.locator(".thread").evaluate((scroller) => {
    const top = scroller.getBoundingClientRect().top;
    const row = [...scroller.querySelectorAll<HTMLElement>("[data-thread-key]")].find(
      (node) => node.getBoundingClientRect().bottom > top + 40,
    );
    if (!row) throw new Error("No mounted reading anchor");
    return { id: row.dataset.threadKey ?? "", top: row.getBoundingClientRect().top - top };
  });
}

test("long threads mount a bounded window while search, task restoration and follow remain usable", async () => {
  const problem = environmentProblem();
  test.skip(Boolean(problem), problem);
  const h = await launchApp({
    reply: "Live appended answer\n<summary><p>Готово.</p></summary>",
    delayMs: 100,
  });
  try {
    await h.page.emulateMedia({ reducedMotion: "reduce" });
    await expect(h.page.locator("#prompt")).toBeVisible();
    await seedHistory(h.cwd);
    await h.page.reload();
    const task = h.page.locator("button.task-row").filter({ hasText: "Virtualized history" });
    await expect(task).toBeVisible();
    await task.click();
    await expect(h.page.locator(".answer").last()).toContainText("UNIQUE_ARCHIVE_0399");
    await expect.poll(() => h.page.locator(".thread-item").count()).toBeLessThanOrEqual(80);
    expect(await h.page.locator(".thread-spacer").count()).toBeGreaterThan(0);
    expect(await h.page.locator(".thread").evaluate((node) => node.scrollHeight)).toBeGreaterThan(
      50_000,
    );

    await h.page.keyboard.press("Control+f");
    await h.page
      .getByRole("textbox", { name: "Поиск по переписке", exact: true })
      .fill("UNIQUE_ARCHIVE_0005");
    await expect(h.page.locator(".is-search-active")).toContainText("UNIQUE_ARCHIVE_0005");
    await expect(h.page.locator(".is-search-active")).toBeInViewport();
    await h.page.keyboard.press("Escape");
    await expect(
      h.page.getByRole("button", { name: "Вниз, к последнему сообщению", exact: true }),
    ).toBeVisible();
    await expect(h.page.getByText("UNIQUE_ARCHIVE_0005", { exact: false })).toBeInViewport();
    const before = await anchor(h.page);
    await h.page.getByRole("button", { name: "Новая задача", exact: true }).click();
    await task.click();
    await expect.poll(async () => (await anchor(h.page)).id).toBe(before.id);
    await expect
      .poll(async () => Math.abs((await anchor(h.page)).top - before.top))
      .toBeLessThan(3);

    for (const [width, height] of [
      [1480, 940],
      [1180, 640],
    ] as const) {
      await h.app.evaluate(
        ({ BrowserWindow }, size) =>
          BrowserWindow.getAllWindows()[0]?.setContentSize(size.width, size.height),
        { width, height },
      );
      await h.page.setViewportSize({ width, height });
      await expect.poll(() => h.page.locator(".thread-item").count()).toBeLessThanOrEqual(80);
      await h.page.screenshot({
        path: test.info().outputPath(`virtual-thread-${width}x${height}.png`),
        animations: "disabled",
      });
    }

    const middle = h.page.locator(".minimap-tick").nth(200);
    await middle.click();
    await expect(middle).toHaveAttribute("aria-current", "location");
    await expect(
      h.page.locator(".thread-item").filter({ hasText: "Review record 0200" }),
    ).toBeInViewport();

    await h.page.getByRole("button", { name: "Вниз, к последнему сообщению", exact: true }).click();
    await expect
      .poll(() =>
        h.page
          .locator(".thread")
          .evaluate((node) => node.scrollHeight - node.scrollTop - node.clientHeight),
      )
      .toBeLessThanOrEqual(2);
    await h.page.locator("#prompt").fill("One more step");
    await h.page.locator("#prompt").press("Enter");
    await expect(h.page.locator(".answer").last()).toContainText("Live appended answer");
    await expect
      .poll(() =>
        h.page
          .locator(".thread")
          .evaluate((node) => node.scrollHeight - node.scrollTop - node.clientHeight),
      )
      .toBeLessThanOrEqual(2);
    const stop = h.page.getByRole("button", { name: "Остановка", exact: true });
    await expect(stop).toBeHidden({ timeout: 3000 });
    await expect.poll(() => h.page.locator(".thread-item").count()).toBeLessThanOrEqual(80);

    // Continuous upward wheel scrolling through newly mounted variable-height rows must progress
    // smoothly upward without snapping back toward the bottom.
    const scroller = h.page.locator(".thread");
    await scroller.hover();
    const anchorOrder = (id: string): number => {
      const [kind, raw] = id.split(":");
      const n = Number(raw);
      return kind === "message" || kind === "answer" ? n : 401 + n;
    };
    const initialAnchor = await anchor(h.page);
    const initialIndex = anchorOrder(initialAnchor.id);
    let previousIndex = initialIndex;
    for (let step = 0; step < 12; step += 1) {
      await h.page.mouse.wheel(0, -320);
      await h.page.waitForTimeout(40);
      const current = await anchor(h.page);
      const currentIndex = anchorOrder(current.id);
      expect(currentIndex).toBeLessThanOrEqual(previousIndex + 1);
      previousIndex = Math.min(previousIndex, currentIndex);
    }
    expect(previousIndex).toBeLessThan(initialIndex - 3);
    await h.page.waitForTimeout(200);
    const settledAnchor = await anchor(h.page);
    await h.page.waitForTimeout(200);
    const afterWaitAnchor = await anchor(h.page);
    expect(afterWaitAnchor.id).toBe(settledAnchor.id);
    expect(Math.abs(afterWaitAnchor.top - settledAnchor.top)).toBeLessThan(4);

    expect(h.consoleErrors).toEqual([]);
  } finally {
    await h.close();
  }
});

test("jump and timeline follow real scroll room, including a clamped last tick and search", async () => {
  const problem = environmentProblem();
  test.skip(Boolean(problem), problem);
  const h = await launchApp();
  try {
    const { page } = h;
    await page.emulateMedia({ reducedMotion: "reduce" });
    await expect(page.locator("#prompt")).toBeVisible();
    await seedHistory(h.cwd, 3);
    await page.reload();
    const task = page.locator("button.task-row").filter({ hasText: "Virtualized history" });
    await task.click();
    await expect(page.locator(".answer").last()).toContainText("UNIQUE_ARCHIVE_0002");
    const thread = page.locator(".thread");
    const jump = page.locator("button.jump");
    const ticks = page.locator(".minimap-tick");
    const remaining = () =>
      thread.evaluate((el) => el.scrollHeight - el.clientHeight - el.scrollTop);
    const resize = async (width: number, height: number) => {
      await h.app.evaluate(
        ({ BrowserWindow }, size) =>
          BrowserWindow.getAllWindows()[0]?.setContentSize(size.width, size.height),
        { width, height },
      );
      await page.setViewportSize({ width, height });
    };
    await resize(1480, 940);
    await expect.poll(() => thread.evaluate((el) => el.scrollHeight - el.clientHeight)).toBe(0);
    await expect(ticks).toHaveCount(0);
    await page.keyboard.press("Control+f");
    await page.locator(".thread-search input").fill("UNIQUE_ARCHIVE_0002");
    await expect(page.locator(".is-search-active")).toContainText("UNIQUE_ARCHIVE_0002");
    await expect(jump).toHaveCount(0);
    await page.keyboard.press("Escape");
    await page.screenshot({ path: test.info().outputPath("thread-fits.png") });

    await page.emulateMedia({ reducedMotion: "no-preference" });
    await resize(1180, 640);
    await expect(ticks).toHaveCount(3);
    await expect
      .poll(() => ticks.first().evaluate((el) => el.clientHeight))
      .toBeGreaterThanOrEqual(24);
    await expect(ticks.last()).toHaveAttribute("aria-current", "location");
    await expect.poll(remaining).toBeLessThanOrEqual(1);
    await ticks.last().click();
    await expect(jump).toHaveCount(0);
    await ticks.first().click();
    await expect.poll(remaining).toBeGreaterThan(1);
    await expect(ticks.first()).toHaveAttribute("aria-current", "location");
    await expect(jump).toBeInViewport({ ratio: 1 });
    await expect.poll(() => thread.evaluate((el) => el.scrollTop)).toBe(0);
    await jump.focus();
    await expect(jump).toBeFocused();
    expect(await thread.evaluate((el) => el.scrollTop)).toBe(0);
    await page.screenshot({ path: test.info().outputPath("thread-reading.png") });
    await jump.click();
    await expect.poll(remaining).toBeLessThanOrEqual(1);
    await expect(jump).toHaveCount(0);
    await page.emulateMedia({ reducedMotion: "reduce" });
    await ticks.last().press("Home");
    await expect(ticks.first()).toBeFocused();
    await page.keyboard.press("Enter");
    await expect(jump).toBeVisible();
    await resize(1480, 940);
    await expect(ticks).toHaveCount(0);
    await expect(jump).toHaveCount(0);
    await resize(1180, 640);
    await expect(ticks.last()).toHaveAttribute("aria-current", "location");
    await expect.poll(remaining).toBeLessThanOrEqual(1);
    await expect(jump).toHaveCount(0);
    expect(h.consoleErrors).toEqual([]);
  } finally {
    await h.close();
  }
});
