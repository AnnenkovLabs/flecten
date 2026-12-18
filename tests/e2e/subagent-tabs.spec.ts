import { mkdir } from "node:fs/promises";
import { join } from "node:path";
import { expect, test } from "@playwright/test";
import { launchApp } from "./fixtures";

test("five named children have live tabs and survive parent stop with independent cancellation", async () => {
  const harness = await launchApp({
    models: {
      "e2e-model": {
        name: "E2E Mock",
        context: 131072,
        output: 4096,
        tools: true,
        reasoning: false,
      },
    },
    holdSummary: true,
    firstCalls: Array.from({ length: 5 }, () => ({
      name: "task",
      arguments: {
        agent: "explore",
        prompt:
          "Read README.md and acknowledge readiness. Do not modify files or invent findings. Return the required role report.",
      },
    })),
  });
  const { app, page } = harness;
  const out = join(process.cwd(), ".flecten/tool-ux");
  await mkdir(out, { recursive: true });
  try {
    await page.emulateMedia({ reducedMotion: "reduce" });
    await app.evaluate(({ BrowserWindow }) =>
      BrowserWindow.getAllWindows()[0]?.setContentSize(1480, 940),
    );
    await page.setViewportSize({ width: 1480, height: 940 });
    await page.locator("#prompt").fill("Подготовь пять субагентов");
    await page.locator("#prompt").press("Enter");
    const tabs = page.locator('[role="tab"][data-tab^="subagent:"]');
    await expect(tabs).toHaveCount(5);
    const names = ["Milo", "Lumi", "Pip", "Kiki", "Nori"];
    for (const [i, name] of names.entries()) {
      await expect(tabs.nth(i)).toContainText(name);
      await expect(tabs.nth(i).locator(".subagent-avatar")).toHaveCount(1);
    }
    const colors = await tabs
      .locator(".subagent-avatar")
      .evaluateAll((icons) =>
        icons.map((icon) => getComputedStyle(icon).getPropertyValue("--avatar-body")),
      );
    expect(new Set(colors).size).toBe(5);
    await page.locator(".run-summary").click();
    await expect(page.locator(".run-details .action-content.is-subagent:visible")).toHaveCount(5);
    await page.locator(".run-summary").click();
    await expect(page.locator(".run-preview .action-content.is-subagent:visible")).toHaveCount(5);
    for (const row of await page.locator(".run-preview .action-content:visible").all())
      await expect(row).not.toContainText("Read README.md and acknowledge");
    await page.screenshot({ path: join(out, "subagents-compact-1480.png") });
    await tabs.nth(1).click();
    await expect(page.locator(".subagent-head")).toContainText("Lumi");
    await expect(page.locator(".subagent-pane")).toContainText("README.md");
    await expect(page.getByRole("log", { name: "Сообщения" })).toContainText("Lumi → Kiki");
    const chatTab = page.locator('[role="tab"][data-tab="chats"]');
    const chats = page.locator("#pane-chats");
    const dialogue = chats.getByRole("log");
    const input = chats.getByRole("textbox");
    const pair = chats.locator(".rooms button").filter({ hasText: "Lumi · Kiki" });
    await chatTab.click();
    await chats.getByRole("searchbox").fill("lumi");
    await pair.click();
    await expect(dialogue.locator("article")).toHaveCount(1);
    await chats.getByRole("searchbox").clear();
    await dialogue.locator("article").hover();
    await dialogue.getByRole("button", { name: "Ответить" }).click();
    await input.fill("Сверьте, пожалуйста, ещё и команды сборки.");
    await chats.locator(".rooms button").filter({ hasText: "Общий чат" }).click();
    await expect(input).toHaveValue("");
    await pair.click();
    await expect(input).toHaveValue("Сверьте, пожалуйста, ещё и команды сборки.");
    await input.press("Enter");
    await expect(dialogue.locator("article")).toHaveCount(2);
    await expect(dialogue.locator("blockquote")).toContainText("Проверяю README.md.");
    await expect(input).toHaveValue("");
    await page.screenshot({ path: join(out, "agent-chats-1480.png") });
    const firstTab = page.getByRole("tab", { name: "Диалог", exact: true });
    await firstTab.click();
    await page.keyboard.press("Escape");
    await expect(page.locator(".composer-bar button.stop")).toHaveCount(0);
    await chatTab.click();
    const team = chats.locator(".rooms button").filter({ hasText: "Общий чат" });
    await team.click();
    await input.fill("Всем участникам");
    await input.press("Shift+Enter");
    await input.pressSequentially("README.md");
    await chats.locator("button.send").click();
    await expect(dialogue.locator("article")).toHaveCount(1);
    await expect(dialogue).toContainText("Всем участникам");
    await page.setViewportSize({ width: 1180, height: 640 });
    await pair.click();
    await expect(dialogue).not.toContainText("Всем участникам");
    await expect(dialogue.locator("article")).toHaveCount(2);
    await page.screenshot({ path: join(out, "agent-chats-1180.png") });
    await page.setViewportSize({ width: 1480, height: 940 });
    await tabs.nth(0).click();
    await expect(page.locator(".subagent-head")).toContainText("Выполняется");
    await page.locator(".stop-child").click();
    await expect(page.locator(".subagent-head")).toContainText("Остановлено");
    await tabs.nth(1).click();
    await expect(page.locator(".subagent-head")).toContainText("Выполняется");
    await page.screenshot({ path: join(out, "subagent-live-1480.png") });
    await harness.releaseSummary();
    await expect(page.locator(".subagent-head")).toContainText("Готово");
    await expect(page.locator(".subagent-pane")).toContainText("Готов к работе");
    await expect(page.locator(".child-error")).toHaveCount(0);
    await expect(page.locator(".subagent-pane .assignment").first()).not.toHaveAttribute(
      "open",
      "",
    );
    for (const [width, height] of [
      [1480, 940],
      [1180, 640],
    ] as const) {
      await app.evaluate(
        ({ BrowserWindow }, [w, h]) =>
          BrowserWindow.getAllWindows()[0]?.setContentSize(w ?? 0, h ?? 0),
        [width, height],
      );
      await page.setViewportSize({ width, height });
      await tabs.nth(4).click();
      await tabs.nth(4).focus();
      await tabs.nth(4).press("ArrowLeft");
      await expect(tabs.nth(3)).toHaveAttribute("aria-selected", "true");
      expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(
        true,
      );
      const pane = await page.locator(".subagent-pane").boundingBox();
      expect(pane && pane.width > 600).toBe(true);
      await page.screenshot({ path: join(out, `subagent-tab-${width}.png`) });
    }
    await page.reload();
    await page.locator(".task-row").filter({ hasText: "Подготовь пять субагентов" }).click();
    await expect(page.locator('[role="tab"][data-tab^="subagent:"]')).toHaveCount(5);
    await expect(page.locator(".workspace-content")).toHaveAttribute("aria-busy", "false");
    await page.getByRole("tab", { name: /Lumi/ }).click();
    await expect(page.locator(".subagent-head")).toContainText("Готово");
    await expect(page.locator(".subagent-pane")).toContainText("Готов к работе");
    await expect(page.getByRole("log", { name: "Сообщения" })).toContainText("Проверяю README.md.");
    await chatTab.click();
    await expect(dialogue.locator("article")).toHaveCount(1);
    await expect(dialogue).toContainText("Всем участникам");
    await pair.click();
    await expect(dialogue.locator("article")).toHaveCount(2);
    await expect(dialogue).toContainText("команды сборки");
    await expect(input).toHaveCount(0);
    expect(harness.consoleErrors).toEqual([]);
  } catch (error) {
    expect(harness.consoleErrors).toEqual([]);
    throw error;
  } finally {
    await harness.close();
  }
});
