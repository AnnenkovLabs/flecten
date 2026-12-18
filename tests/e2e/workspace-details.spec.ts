import { expect, test } from "@playwright/test";
import { launchApp } from "./fixtures";

async function compactWindow(h: Awaited<ReturnType<typeof launchApp>>) {
  await h.app.evaluate(({ BrowserWindow }) => {
    BrowserWindow.getAllWindows()[0]?.setContentSize(1180, 640);
  });
  await h.page.setViewportSize({ width: 1180, height: 640 });
}

test("new task keeps the picker and slash suggestions in reach without scrolling the page", async () => {
  const h = await launchApp({ locale: "en", appProfile: true, projectless: true });
  const { page } = h;
  try {
    await compactWindow(h);
    const trigger = page.locator(".ns-picker-trigger");
    const choices = page.locator(".ns-picker-menu button");
    await trigger.press("ArrowDown");
    await expect(choices.first()).toBeFocused();
    await page.keyboard.press("End");
    await expect(choices.last()).toBeFocused();
    await page.keyboard.press("Escape");
    await expect(trigger).toBeFocused();

    const prompt = page.locator("#prompt");
    await prompt.focus();
    await page.getByRole("button", { name: "Attach files", exact: true }).hover();
    await expect(page.getByRole("tooltip")).toBeVisible();
    await page.keyboard.type("/");
    await expect(page.getByRole("tooltip")).toBeHidden();
    const menu = page.locator(".lh-slash-menu");
    await expect(prompt).toHaveAttribute("aria-controls", "slash-menu");
    await expect(prompt).toHaveAttribute("aria-activedescendant", "slash-menu-option-0");
    const modelButton = page.locator(".model-button");
    await modelButton.hover();
    // Wait beyond the normal hover delay to cover a second tooltip over the list.
    await page.waitForTimeout(600);
    await expect(page.getByRole("tooltip")).toBeHidden();
    const names = menu.locator(".lh-command-name");
    await expect(names.first()).toHaveText("/new");
    await expect(names.filter({ hasText: "/clear" })).toHaveCount(0);
    await expect(names.filter({ hasText: "/models" })).toHaveCount(0);
    await expect(menu.locator(".lh-command-hint")).toHaveCount(0);
    const inView = () =>
      menu.evaluate((el) => {
        const bounds = el.getBoundingClientRect();
        const row = el.querySelector('[aria-selected="true"]');
        const active = row?.getBoundingClientRect();
        const description = row?.querySelector(".lh-command-desc");
        return (
          bounds.bottom <= window.innerHeight - 6 &&
          bounds.top >= 0 &&
          !!active &&
          active.top >= bounds.top - 1 &&
          active.bottom <= bounds.bottom + 1 &&
          (description?.clientHeight ?? 0) >= 16 &&
          document.querySelector(".ns")?.scrollTop === 0
        );
      });
    await expect.poll(inView).toBe(true);
    for (let index = 0; index < 6; index++) await page.keyboard.press("ArrowDown");
    await expect(prompt).toHaveAttribute("aria-activedescendant", "slash-menu-option-6");
    await expect.poll(inView).toBe(true);
    for (let index = 0; index < 4; index++) await page.keyboard.press("ArrowUp");
    await expect.poll(inView).toBe(true);
    await page.keyboard.press("Escape");
    await expect(menu).toHaveCount(0);
    await expect(prompt).toBeFocused();
    await expect(prompt).not.toHaveAttribute("aria-activedescendant");
    await expect(prompt).not.toHaveAttribute("aria-controls");

    for (const send of ["enter", "click", "button"]) {
      await prompt.fill("/models E2E Mock");
      await expect(names.first()).toHaveText("/model");
      await expect(menu.locator(".lh-command-hint")).toHaveText("[model]");
      if (send === "enter") await prompt.press("Enter");
      else if (send === "click") await names.first().click();
      else await page.locator(".composer-primary.send").click();
      const picker = page.locator("input[data-picker-focus]");
      await expect(picker).toHaveValue("E2E Mock");
      await expect(picker).toBeFocused();
      await expect(menu).toHaveCount(0);
      await page.keyboard.press("Escape");
      await expect(picker).toHaveCount(0);
    }
    await prompt.fill("/not-a-command");
    await expect(menu.getByRole("status")).toBeVisible();
    await expect(prompt).not.toHaveAttribute("aria-activedescendant");
    await prompt.fill("/reset");
    await expect(names.first()).toHaveText("/new");
    await prompt.press("Enter");
    await expect(prompt).toHaveText("");
    expect(h.consoleErrors).toEqual([]);
  } finally {
    await h.close();
  }
});

test("find, diff disclosures and safe checkpoint cancellation in a real conversation", async () => {
  const h = await launchApp({
    locale: "en",
    reply: "Project checked.",
    firstCalls: [
      {
        name: "write",
        arguments: {
          path: "src/views/profile/components/something-with-a-long-name/Display.ts",
          content: "export const display = true;\n",
        },
      },
    ],
  });
  const { page } = h;
  try {
    await compactWindow(h);
    const prompt = page.locator("#prompt");
    await prompt.fill("Check README and add a display file");
    await prompt.press("Enter");
    await expect(page.locator(".thread")).toContainText("Project checked.");
    await prompt.fill("/search README");
    await expect(page.locator(".lh-slash-row.is-active .lh-command-name")).toHaveText("/find");
    await prompt.press("Enter");
    const find = page.locator(".thread-search input");
    await expect(find).toHaveValue("README");
    await expect(find).toBeFocused();
    await find.press("Escape");
    await page.keyboard.press("Control+f");
    await find.fill("README");
    await expect
      .poll(() =>
        page.evaluate(() => {
          const search = document.querySelector(".thread-search")?.getBoundingClientRect();
          const first = document.querySelector(".msg.user")?.getBoundingClientRect();
          return !!first && !!search && search.bottom <= first.top + 1;
        }),
      )
      .toBe(true);
    await page.keyboard.press("Escape");
    await expect(prompt).toBeFocused();

    await page.locator("#tab-changes").first().click();
    await expect(page.locator(".diff-path .filename")).toHaveText("Display.ts");
    const hunk = page.locator(".hunk-head");
    await expect(hunk).toHaveAttribute("aria-expanded", "true");
    await hunk.press("Enter");
    await expect(hunk).toHaveAttribute("aria-expanded", "false");
    await expect(page.locator(".hunk-lines")).toBeHidden();
    await hunk.press("Space");
    await expect(page.locator(".hunk-lines")).toBeVisible();

    await page.locator("#tab-thread").first().click();
    await prompt.fill("/checkpoints");
    await expect(page.locator(".lh-slash-row.is-active .lh-command-name")).toHaveText("/rewind");
    await prompt.press("Enter");
    const rollback = page.locator(".checkpoint-actions").getByRole("button", { name: "Roll back" });
    const dialog = page.getByRole("dialog", { name: "Restore files to before the action?" });
    const cancel = dialog.getByRole("button", { name: "Cancel" });
    await expect(rollback).toBeEnabled();
    const rowHeight = await page.locator(".checkpoint").evaluate((el) => el.clientHeight);
    await rollback.click();
    await expect(cancel).toBeFocused();
    expect(await page.locator(".checkpoint").evaluate((el) => el.clientHeight)).toBe(rowHeight);
    await page.keyboard.press("Escape");
    await expect(dialog).toHaveCount(0);
    await expect(rollback).toBeFocused();
    await page.emulateMedia({ reducedMotion: "reduce" });
    await rollback.press("Enter");
    await cancel.click();
    await expect(dialog).toHaveCount(0);
    await expect(rollback).toBeFocused();
    expect(h.consoleErrors).toEqual([]);
  } finally {
    await h.close();
  }
});
