import { readFile } from "node:fs/promises";
import { join } from "node:path";
import { expect, test } from "@playwright/test";
import { chooseSelect } from "./custom-select";
import { environmentProblem, launchApp } from "./fixtures";

test("settings save practical preferences and apply them to the composer", async () => {
  const problem = environmentProblem();
  test.skip(Boolean(problem), problem);
  const h = await launchApp({
    delayMs: 1500,
    models: {
      "e2e-model": { name: "E2E Mock", context: 131072, output: 4096, tools: true },
      "equal-limits": { name: "Equal limits", context: 32768, output: 32768, disabled: true },
    },
  });
  try {
    const { page } = h;
    await page.getByRole("button", { name: "Настройки", exact: true }).click();
    const dialog = page.locator("dialog.settings-dialog");
    await expect(dialog.locator("#settings-general")).toBeVisible();
    await expect(dialog.getByText("Ходов на задачу", { exact: true })).toHaveCount(0);
    await expect(dialog.getByText("TTL каталога, часов", { exact: true })).toHaveCount(0);
    await chooseSelect(page.getByLabel("Отправка сообщения", { exact: true }), "modifier-enter");
    await chooseSelect(page.getByLabel("Сообщения во время работы", { exact: true }), "steer");
    await page.getByLabel("Одновременные задачи", { exact: true }).fill("8");
    await page.getByRole("button", { name: "Терминал и инструменты", exact: true }).click();
    await page.getByLabel("Переводить в фон через, с", { exact: true }).fill("60");
    await expect(page.getByLabel("Макс. вывод, байт", { exact: true })).toBeHidden();
    await page.getByRole("button", { name: "История и откат", exact: true }).click();
    await page.getByLabel("Хранить снимки, дней", { exact: true }).fill("21");
    await expect(page.getByRole("button", { name: "Сохранить", exact: true })).toBeEnabled();
    await expect(dialog.getByRole("button", { name: "Бюджеты", exact: true })).toHaveCount(0);
    await page.getByLabel("Хранить снимки, дней", { exact: true }).fill("0");
    await expect(page.getByRole("button", { name: "Сохранить", exact: true })).toBeDisabled();
    await expect(dialog.locator(".settings-foot")).toContainText("Хранение снимков: От 1 до 365.");
    await expect(
      dialog.locator(".settings-foot").getByText("Не сохранено", { exact: true }),
    ).toHaveCount(0);
    for (const [width, height] of [
      [1480, 940],
      [1180, 640],
    ] as const) {
      await h.app.evaluate(
        ({ BrowserWindow }, size) => {
          BrowserWindow.getAllWindows()[0]?.setContentSize(size.width, size.height);
        },
        { width, height },
      );
      await page.setViewportSize({ width, height });
      await page.getByRole("button", { name: "Общее", exact: true }).click();
      await expect(dialog.locator(".settings-foot").getByRole("alert")).toContainText(
        "Хранение снимков: От 1 до 365.",
      );
      await page.screenshot({ path: test.info().outputPath(`blocked-save-${width}.png`) });
    }
    await page.getByRole("button", { name: "История и откат", exact: true }).click();
    await page.getByLabel("Хранить снимки, дней", { exact: true }).fill("21");
    await page.getByRole("button", { name: "Сохранить", exact: true }).click();
    await expect(dialog.getByText("Сохранено", { exact: true })).toBeVisible();
    const saved = JSON.parse(await readFile(join(h.cwd, "flecten.config.json"), "utf8"));
    expect(saved.ui).toEqual({ sendShortcut: "modifier-enter", followUpBehavior: "steer" });
    expect(saved.sessions.maxConcurrent).toBe(8);
    expect(saved.terminal.commandTimeoutMs).toBe(60_000);
    expect(saved.checkpoints.maxAgeDays).toBe(21);
    expect(saved.budgets).toEqual({});
    expect(saved.loop.maxTurns).toBe(0);
    expect(saved.maxOutputTokens).toBe(0);
    await dialog.getByRole("button", { name: "Закрыть", exact: true }).click();
    await page.reload();
    await expect(page.getByRole("region", { name: "Новая задача", exact: true })).toBeVisible();
    const prompt = page.locator("#prompt");
    await prompt.fill("Read README.md");
    await expect(page.getByRole("button", { name: "Отправить", exact: true })).toBeEnabled();
    await prompt.press("Enter");
    await prompt.press("x");
    await expect(prompt).toHaveText("Read README.md\nx");
    await prompt.press("Control+Enter");
    await expect(prompt).toHaveText("");
    await expect(page.getByRole("button", { name: "Остановка", exact: true })).toBeVisible();
    await expect(page.locator("iframe.summary")).toBeVisible();
    expect(h.consoleErrors).toEqual([]);
  } finally {
    await h.close();
  }
});

test("browsing settings, model sheets, and unchanged controls does not mark settings dirty", async () => {
  const problem = environmentProblem();
  test.skip(Boolean(problem), problem);
  const h = await launchApp({
    locale: "en",
    models: {
      "e2e-model": { name: "E2E Mock", context: 131072, output: 4096, tools: true },
    },
  });
  try {
    const { page } = h;
    await page.emulateMedia({ reducedMotion: "reduce" });
    await page.getByRole("button", { name: "Settings", exact: true }).click();
    const dialog = page.locator("dialog.settings-dialog");
    await expect(dialog.locator("#settings-general")).toBeVisible();

    // Re-selecting an already active dropdown option must not dirty settings.
    await chooseSelect(
      dialog.getByRole("combobox", { name: "Send message", exact: true }),
      "enter",
    );
    await chooseSelect(
      dialog.getByRole("combobox", { name: "Recognition engine", exact: true }),
      "api",
    );

    // Visit every settings section without modifying values.
    await dialog.getByRole("button", { name: "Appearance", exact: true }).click();
    await dialog.getByRole("button", { name: "Themes", exact: true }).click();
    await dialog.getByRole("button", { name: "Models", exact: true }).click();
    await dialog.getByRole("combobox", { name: "Active search provider", exact: true }).click();
    await page.getByRole("option", { name: /DuckDuckGo/ }).click();

    await dialog.getByRole("button", { name: "Access", exact: true }).click();
    await dialog.getByText("Advanced access settings", { exact: true }).click();
    await dialog.getByRole("button", { name: "History and rollback", exact: true }).click();
    await dialog.getByRole("button", { name: "Terminal and tools", exact: true }).click();
    await dialog.getByRole("button", { name: "MCP", exact: true }).click();
    await dialog.getByRole("button", { name: "Hooks", exact: true }).click();
    await dialog.getByRole("button", { name: "Skills", exact: true }).click();
    await dialog.getByRole("button", { name: "About", exact: true }).click();
    await expect(dialog.getByRole("button", { name: "Save", exact: true })).toBeDisabled();

    // Inspect a provider, focus/blur connection & advanced fields, and open a model sheet.
    await dialog.getByRole("button", { name: "Providers", exact: true }).click();
    const apiUrl = dialog.getByLabel("API URL", { exact: true });
    await apiUrl.focus();
    await apiUrl.blur();
    await expect(dialog.getByRole("button", { name: "Save", exact: true })).toBeDisabled();

    await dialog.getByRole("tab", { name: "Advanced", exact: true }).click();
    await dialog.getByText("Advanced protocol settings", { exact: true }).click();
    const headersInput = dialog.getByLabel("Headers (JSON)", { exact: true });
    await headersInput.focus();
    await headersInput.blur();
    await expect(dialog.getByRole("button", { name: "Save", exact: true })).toBeDisabled();

    await dialog.getByRole("tab", { name: "Models", exact: true }).click();
    await dialog.getByRole("button", { name: "Configure model E2E Mock", exact: true }).click();
    const modelSheet = page.locator("dialog.model-sheet");
    await expect(modelSheet).toBeVisible();
    await modelSheet.getByText("Additional fields", { exact: true }).click();
    await modelSheet.getByRole("button", { name: "Done", exact: true }).click();
    await expect(modelSheet).toHaveCount(0);

    await expect(dialog.getByRole("button", { name: "Save", exact: true })).toBeDisabled();
    await expect(
      dialog.locator(".settings-foot").getByText("Not saved", { exact: true }),
    ).toHaveCount(0);

    for (const [width, height] of [
      [1480, 940],
      [1180, 640],
    ] as const) {
      await h.app.evaluate(
        ({ BrowserWindow }, size) => {
          BrowserWindow.getAllWindows()[0]?.setContentSize(size.width, size.height);
        },
        { width, height },
      );
      await page.setViewportSize({ width, height });
      await page.screenshot({
        path: test.info().outputPath(`settings-clean-${width}x${height}.png`),
      });
    }

    // Closing must succeed immediately without a "Close without saving?" prompt.
    await dialog.getByRole("button", { name: "Close", exact: true }).click();
    await expect(dialog).toHaveCount(0);
    expect(h.consoleErrors).toEqual([]);
  } finally {
    await h.close();
  }
});
