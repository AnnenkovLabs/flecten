import { expect, test } from "@playwright/test";
import { launchApp } from "./fixtures";

test("chat actions follow the invoker, protect live runs and keep destructive actions separate", async () => {
  const h = await launchApp({ locale: "en", holdSummary: true });
  const { page } = h;
  try {
    const prompt = page.locator("#prompt");
    const title = "Read README and check the menu";
    await prompt.fill(title);
    await prompt.press("Enter");
    await expect(page.getByRole("status", { name: "Preparing summary" })).toBeVisible();

    const row = page.locator(".sidebar .task").first();
    const chat = row.locator(".task-row");
    const trigger = row.locator(".task-more");
    const menu = row.getByRole("menu");
    const first = menu.getByRole("menuitem", { name: "Rename" });
    const last = menu.getByRole("menuitem", { name: "Delete" });
    const dialog = page.getByRole("dialog", { name: "Delete task?" });
    await trigger.hover();
    await expect(page.getByRole("tooltip", { name: "Actions" })).toBeVisible();
    await trigger.click();
    await expect(menu).toHaveAccessibleName(`Actions: ${title}`);
    await expect(trigger).toHaveAttribute("aria-expanded", "true");
    await expect(page.getByRole("tooltip")).toHaveCount(0);
    await expect(first).toBeFocused();
    await expect(menu.getByRole("menuitem")).toHaveText([
      "Rename",
      "Fork",
      "Export history",
      "Delete",
    ]);
    await expect(last).toBeDisabled();
    await expect(last).toHaveAccessibleDescription("The task is still running. Stop it first");
    await page.keyboard.press("End");
    await expect(last).toBeFocused();
    await page.keyboard.press("Enter");
    await expect(dialog).toHaveCount(0);
    await expect(menu).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(trigger).toBeFocused();
    await expect(trigger).toHaveAttribute("aria-expanded", "false");
    await h.releaseSummary();
    await expect(row.locator(".task-status.done")).toBeVisible();

    await trigger.press("ArrowUp");
    await expect(last).toBeFocused();
    await page.keyboard.press("ArrowDown");
    await expect(first).toBeFocused();
    await page.keyboard.press("ArrowUp");
    await expect(last).toBeFocused();
    await page.keyboard.press("Home");
    await expect(first).toBeFocused();
    await page.keyboard.press("Shift+Tab");
    await expect(chat).toBeFocused();
    await expect(menu).toHaveCount(0);

    const height = await row.evaluate((node) => node.getBoundingClientRect().height);
    await chat.click({ button: "right" });
    await expect(first).toBeFocused();
    await page.keyboard.press("Enter");
    const editor = row.getByRole("textbox", { name: "New task name" });
    await expect(editor).toBeFocused();
    expect(await row.evaluate((node) => node.getBoundingClientRect().height)).toBe(height);
    await editor.fill("Not saved");
    await editor.press("Escape");
    await expect(chat).toBeFocused();
    await expect(chat).toHaveText(title);

    await trigger.press("Space");
    await expect(first).toBeFocused();
    await page.keyboard.press("Enter");
    await editor.fill("Renamed chat");
    await editor.press("Enter");
    await expect(trigger).toBeFocused();
    await expect(chat).toHaveText("Renamed chat");

    await trigger.press("Enter");
    await last.click();
    await expect(dialog).toHaveAccessibleDescription("Renamed chat");
    await expect(dialog.getByRole("button", { name: "Cancel" })).toBeFocused();
    await page.keyboard.press("Escape");
    await expect(trigger).toBeFocused();
    await page.emulateMedia({ reducedMotion: "reduce" });
    await trigger.click();
    await last.click();
    await dialog.getByRole("button", { name: "Delete" }).click();
    await expect(row).toHaveCount(0);
    await expect(prompt).toBeFocused();
    expect(h.consoleErrors).toEqual([]);
  } finally {
    await h.close();
  }
});
