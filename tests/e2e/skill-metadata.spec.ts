import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { expect, test } from "@playwright/test";
import { environmentProblem, launchApp } from "./fixtures";
import { hiddenScreenshot } from "./hidden-screenshot";

test("the metadata window appears during a run, writes cards, and reports delivered skills", async () => {
  const problem = environmentProblem();
  test.skip(Boolean(problem), problem);
  mkdirSync(".flecten/skills-preview", { recursive: true });
  const state = mkdtempSync(join(tmpdir(), "flecten-e2e-state-"));
  const h = await launchApp({
    locale: "ru",
    delayMs: 1500,
    stateDir: state,
    skills: { sources: ["project-flecten"], builtin: false },
    models: {
      "e2e-model": {
        name: "E2E Mock",
        context: 131072,
        output: 4096,
        tools: true,
        reasoning: true,
        reasoningLevels: ["low", "medium", "high"],
      },
    },
  });
  try {
    const { page } = h;
    for (const name of ["release", "changelog", "review", "tests", "docs", "perf"]) {
      const directory = join(h.cwd, ".flecten/skills", name);
      mkdirSync(directory, { recursive: true });
      writeFileSync(
        join(directory, "SKILL.md"),
        `---\nname: ${name}\ndescription: About ${name}\n---\nBody of ${name}.\n`,
      );
    }
    // The running service reads new skill folders on reload.
    await page.getByRole("button", { name: "Настройки", exact: true }).click();
    await page.getByRole("button", { name: "Навыки", exact: true }).click();
    await page.getByRole("button", { name: "Перезагрузить навыки", exact: true }).click();
    await expect(
      page.locator(".st-details > summary").filter({ hasText: "release" }),
    ).toBeVisible();
    for (const [width, height] of [
      [1480, 940],
      [1180, 640],
    ] as const) {
      await page.setViewportSize({ width, height });
      const heading = page.getByRole("heading", { name: "Метаданные навыков" });
      await heading.scrollIntoViewIfNeeded();
      await hiddenScreenshot(h, `.flecten/skills-preview/settings-${width}.png`);
    }
    await page.getByRole("button", { name: "Закрыть", exact: true }).click();

    const window = page.getByRole("region", { name: "Помогите агентам находить нужный навык" });
    await expect(window).toHaveCount(0);
    await page.setViewportSize({ width: 1480, height: 940 });
    const composer = page.locator("#prompt:visible");
    await composer.fill("выкати новую версию");
    await composer.press("Enter");
    await expect(window).toBeVisible();
    await expect(window.getByText("Навыков без метаданных: 6.", { exact: false })).toBeVisible();
    await expect(page.getByText("Навыки добавлены в контекст").first()).toBeVisible();
    await window.locator(".model-button").click();
    await page
      .getByRole("radiogroup", { name: "Уровень рассуждений модели" })
      .getByRole("radio", { name: "низкий" })
      .click();
    await page.keyboard.press("Escape");
    await expect(window.locator(".model-button")).toContainText("низкий");
    for (const [width, height] of [
      [1180, 640],
      [1480, 940],
    ] as const) {
      await page.setViewportSize({ width, height });
      await hiddenScreenshot(h, `.flecten/skills-preview/offer-${width}.png`);
      const box = await window.boundingBox();
      const input = await composer.boundingBox();
      if (!box || !input) throw new Error("The window or composer has no visible bounds");
      expect(box.x + box.width).toBeLessThanOrEqual(width);
      expect(box.y + box.height).toBeLessThanOrEqual(height);
    }

    await window.getByRole("button", { name: "Написать метаданные", exact: true }).click();
    await expect(page.getByRole("region", { name: "Пишем метаданные навыков" })).toBeVisible();
    await hiddenScreenshot(h, ".flecten/skills-preview/writing-1480.png");
    const ready = page.getByRole("region", { name: "Метаданные навыков готовы" });
    await expect(ready).toBeVisible();
    await hiddenScreenshot(h, ".flecten/skills-preview/ready-1480.png");
    await ready.getByRole("button", { name: "Закрыть", exact: true }).click();
    await expect(ready).toHaveCount(0);

    const saved = JSON.parse(readFileSync(join(state, "skill-cards.json"), "utf8"));
    expect(Object.keys(saved.cards)).toHaveLength(6);
    expect(saved.model).toEqual({ provider: "e2e", model: "e2e-model", reasoning: "low" });
    expect(h.consoleErrors).toEqual([]);
  } finally {
    await h.close();
    rmSync(state, { recursive: true, force: true });
  }
});
