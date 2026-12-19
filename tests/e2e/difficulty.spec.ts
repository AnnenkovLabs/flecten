import { mkdirSync } from "node:fs";
import { readdir, readFile } from "node:fs/promises";
import { join } from "node:path";
import { expect, test } from "@playwright/test";
import { environmentProblem, launchApp, repoRoot } from "./fixtures";
import { hiddenScreenshot } from "./hidden-screenshot";

test("the composer offers a difficulty, keeps it per chat and the model receives it", async () => {
  const problem = environmentProblem();
  test.skip(Boolean(problem), problem);
  const h = await launchApp({
    conversation: false,
    firstCalls: [],
    reply: "Готово.",
    models: {
      "e2e-model": {
        name: "Claude Opus 5.5 Long Context",
        context: 128000,
        output: 4096,
        tools: true,
        reasoning: true,
        variants: { fast: { name: "Fast" } },
      },
    },
  });
  const artifacts = join(repoRoot, ".flecten/difficulty-review");
  mkdirSync(artifacts, { recursive: true });
  try {
    const { page } = h;
    await page.emulateMedia({ reducedMotion: "reduce" });
    const trigger = page.locator('.composer-select[aria-label^="Сложность"]');
    const menu = page.getByRole("listbox", { name: "Сложность" });
    for (const size of [
      { width: 1480, height: 940 },
      { width: 1180, height: 640 },
    ]) {
      await page.setViewportSize(size);
      await expect(trigger).toHaveText("");
      await hiddenScreenshot(h, join(artifacts, `standard-${size.width}.png`));
      await trigger.click();
      await expect(menu.getByRole("option")).toHaveCount(6);
      await hiddenScreenshot(h, join(artifacts, `menu-${size.width}.png`));
      await menu.getByRole("option", { name: "UX Overthink" }).click();
      await expect(trigger).toHaveText("UX Overthink");
      expect(
        await page.locator(".composer-bar").evaluate((bar) => bar.scrollWidth <= bar.clientWidth),
      ).toBe(true);
      await hiddenScreenshot(h, join(artifacts, `chosen-${size.width}.png`));
      await trigger.press("ArrowDown");
      await page.keyboard.press("Home");
      await page.keyboard.press("Enter");
      await expect(trigger).toHaveAttribute("aria-label", "Сложность: Standard");
    }

    await trigger.click();
    await menu.getByRole("option", { name: "Flash" }).click();
    await page.locator("#prompt").fill("Сделай кнопку");
    await page.locator("#prompt").press("Enter");
    await expect(page.locator(".msg.user .bubble").last()).toHaveText("Сделай кнопку");
    await expect(page.locator(".msg.user")).not.toContainText("Difficulty");
    await expect(trigger).toBeEnabled();
    const journal = async () => {
      const root = join(h.cwd, ".flecten");
      const files = (await readdir(root, { recursive: true })).filter((path) =>
        path.endsWith("events.jsonl"),
      );
      return (await Promise.all(files.map((path) => readFile(join(root, path), "utf8")))).join("");
    };
    await expect.poll(journal).toContain("Сделай кнопку\\n\\n## Difficulty: Flash");
    await hiddenScreenshot(h, join(artifacts, "thread-1180.png"));

    await page.reload();
    await expect(page.locator(".msg.user .bubble").last()).toHaveText("Сделай кнопку");
    await expect(trigger).toHaveText("Flash");
    await page.keyboard.press("Control+n");
    await expect(trigger).toHaveAttribute("aria-label", "Сложность: Standard");

    await page.getByText("Сделай кнопку", { exact: true }).first().click();
    await expect(trigger).toHaveText("Flash");
    await page.getByRole("button", { name: "IDE", exact: true }).click();
    const sidebarBar = page.locator(".agent-sidebar .composer-bar");
    await expect(sidebarBar.locator('[aria-label="Сложность: Flash"]')).toBeVisible();
    expect(await sidebarBar.evaluate((bar) => bar.scrollWidth <= bar.clientWidth)).toBe(true);
    await hiddenScreenshot(h, join(artifacts, "ide-1180.png"));
  } finally {
    await h.close();
  }
});

test("Persistent shows its spend while it works and the fresh look as a card of its own", async () => {
  const problem = environmentProblem();
  test.skip(Boolean(problem), problem);
  const h = await launchApp({ conversation: false, delayMs: 1200, reply: "Гараж готов." });
  const artifacts = join(repoRoot, ".flecten/difficulty-review");
  mkdirSync(artifacts, { recursive: true });
  try {
    const { page } = h;
    await page.emulateMedia({ reducedMotion: "reduce" });
    await page.setViewportSize({ width: 1180, height: 640 });
    const trigger = page.locator('.composer-select[aria-label^="Сложность"]');
    await trigger.click();
    await page.getByRole("option", { name: "Persistent" }).click();
    await page.locator("#prompt").fill("Построй гараж");
    await page.locator("#prompt").press("Enter");
    const spent = page.locator(".strip .spent");
    await expect(spent).toContainText("0 мин");
    await hiddenScreenshot(h, join(artifacts, "persistent-working-1180.png"));

    await expect(trigger).toBeEnabled({ timeout: 30_000 });
    await expect(spent).toHaveCount(0);
    const objection = page.getByText("В гараже нет ворот.", { exact: true });
    await expect(objection).toBeVisible();
    await page.locator(".run .run-summary").last().click();
    await expect(page.getByText("Свежий взгляд", { exact: true })).toBeVisible();
    await hiddenScreenshot(h, join(artifacts, "persistent-done-1180.png"));
    await page.reload();
    await expect(objection).toBeVisible();
    await page.setViewportSize({ width: 1480, height: 940 });
    await hiddenScreenshot(h, join(artifacts, "persistent-done-1480.png"));
  } finally {
    await h.close();
  }
});
