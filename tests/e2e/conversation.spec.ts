import { readdir, readFile, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { expect, test } from "@playwright/test";
import { environmentProblem, launchApp } from "./fixtures";

test("Talker and Worker render as one unified agent with collapsible RunGroups, live streaming, mid-run chat, and HTML final summary", async () => {
  test.skip(Boolean(environmentProblem()), environmentProblem());
  const h = await launchApp({ conversation: null });
  try {
    const { page } = h;
    await page.emulateMedia({ reducedMotion: "no-preference" });
    await page.getByRole("button", { name: "Настройки", exact: true }).click();
    const dialog = page.locator("dialog.settings-dialog");
    await dialog.getByRole("button", { name: "Модели", exact: true }).click();
    const conversation = dialog.getByRole("checkbox", {
      name: "Отделить общение от выполнения",
      includeHidden: true,
    });
    await expect(conversation).toBeChecked();
    await expect(conversation).toBeVisible();
    await dialog.getByRole("button", { name: "Закрыть", exact: true }).click();
    await page.locator("#prompt").fill("Проверь проект, сохрани API");
    await page.getByRole("button", { name: "Отправить", exact: true }).click();
    const talker = page.locator("#pane-thread");
    // No separate Worker tab or Worker pane: feels like one unified agent.
    await expect(page.getByRole("tab", { name: /^Действия Worker/ })).toHaveCount(0);
    await expect(page.locator("#pane-worker")).toHaveCount(0);

    // Wait for both RunGroup segments (read+glob grouped, then live bash) and progress text.
    const runs = talker.locator(".thread .run");
    await expect(runs).toHaveCount(2);
    const intro = talker.locator(".answer").filter({ hasText: "Сначала проверю документацию." });
    const progress = talker
      .locator(".answer")
      .filter({ hasText: "Документация прочитана. Теперь сверю реализацию." });
    await expect(intro).toHaveCount(1);
    await expect(progress).toHaveCount(1);

    // First RunGroup contains grouped read + glob (internal context/worker tools are hidden).
    await expect(runs.first().locator(".run-summary")).toContainText("2 действия");
    // Live second RunGroup previews the running bash command directly in the conversation.
    const liveCommand = runs
      .nth(1)
      .locator(".run-preview .action-item")
      .filter({ hasText: "WORKER_STREAM_BEGIN" });
    await expect(liveCommand).toBeVisible();
    await liveCommand.locator("button.action").click();
    await expect(liveCommand.locator(".detail")).toContainText("WORKER_LIVE_OUTPUT");
    await expect(liveCommand.locator(".action-cancel")).toBeEnabled();

    const actions = page.getByRole("group", { name: "Действия агента" });
    await expect(actions.getByRole("button")).toHaveCount(1);
    await expect(page.getByRole("button", { name: "Отправить", exact: true })).toHaveCount(0);
    await expect(talker.locator(".summary-frame")).toHaveCount(0);
    await expect(talker.locator(".answer-actions")).toHaveCount(0);
    await expect(talker.locator(".answer-foot")).toHaveCount(0);

    // User can converse seamlessly while execution continues in the background.
    await page.locator("#prompt").fill("Ты можешь отвечать, пока идёт проверка?");
    await expect(actions.getByRole("button")).toHaveCount(3);
    await actions.getByRole("button", { name: "Отправить", exact: true }).click();
    await expect(talker.locator(".answer").last()).toContainText("Можем общаться во время работы.");
    await expect(actions.getByRole("button")).toHaveCount(1);
    await expect(talker.locator(".summary-frame")).toHaveCount(0);

    for (const [width, height] of [
      [1480, 940],
      [1180, 640],
    ] as const) {
      await h.app.evaluate(
        ({ BrowserWindow }, size) =>
          BrowserWindow.getAllWindows()[0]?.setContentSize(size.width, size.height),
        { width, height },
      );
      await page.setViewportSize({ width, height });
      expect(
        await talker
          .locator(".thread")
          .evaluate((element) => element.scrollWidth <= element.clientWidth + 1),
      ).toBe(true);
      await page.screenshot({
        path: test.info().outputPath(`conversation-${width}.png`),
        animations: "disabled",
      });
    }

    await writeFile(join(h.cwd, "worker-release"), "go");
    await talker.locator(".thread").evaluate((element) => {
      element.scrollTop = element.scrollHeight;
    });
    await expect(talker.locator(".summary-frame")).toHaveCount(1);
    const workerId = (await readdir(join(h.cwd, ".flecten/sessions"))).find((id) =>
      id.endsWith("_worker"),
    );
    expect(workerId).toBeDefined();
    if (!workerId) throw new Error("Worker session archive was not created");
    const pages = join(h.cwd, ".flecten/sessions", workerId, "pages");
    expect(await readFile(join(pages, "1.md"), "utf8")).toContain("Preserve the public API");
    expect(await readFile(join(pages, "1.transcript.md"), "utf8")).toContain("WORKER_STREAM_END");

    const summaryAnswer = talker.locator(".answer").filter({ has: page.locator(".summary-frame") });
    await expect(talker.locator(".answer-actions")).toHaveCount(1);
    await expect(talker.locator(".answer-foot")).toHaveCount(1);
    await expect(summaryAnswer.locator(".answer-time")).toBeVisible();
    await expect(
      summaryAnswer.getByRole("button", { name: "Скопировать ответ", exact: true }),
    ).toBeVisible();
    await expect(
      summaryAnswer.getByRole("button", { name: "Повторить", exact: true }),
    ).toBeVisible();

    await page.reload();
    const task = page
      .locator("button.task-row")
      .filter({ hasText: "Проверь проект, сохрани API" })
      .first();
    await expect(task).toBeVisible();
    await task.click();
    await expect(talker.locator(".thread .run")).toHaveCount(2);
    await expect(talker.locator(".summary-frame")).toHaveCount(1);
    await expect(talker.locator(".answer-actions")).toHaveCount(1);
    await expect(
      talker
        .locator(".msg.user .bubble")
        .filter({ hasText: "Ты можешь отвечать, пока идёт проверка?" }),
    ).toHaveCount(1);
    expect(h.consoleErrors).toEqual([]);
  } finally {
    await h.close();
  }
});
