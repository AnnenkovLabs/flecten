import { mkdir, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { expect, test } from "@playwright/test";
import { type AppHarness, launchApp } from "./fixtures";

async function resize({ app, page }: AppHarness, width: number, height: number) {
  await app.evaluate(
    ({ BrowserWindow }, size) =>
      BrowserWindow.getAllWindows()[0]?.setContentSize(size.width, size.height),
    { width, height },
  );
  await page.setViewportSize({ width, height });
}

test("IDE menus, file tree and compact search keep the keyboard on the right surface", async () => {
  const h = await launchApp({ locale: "en" });
  const { page, cwd } = h;
  try {
    await mkdir(join(cwd, "nested"));
    await writeFile(join(cwd, "nested/one.ts"), "export const specimen = 7;\n");
    await resize(h, 1480, 940);
    await page.getByRole("button", { name: "IDE", exact: true }).click();
    await expect(page.locator(".ide-welcome")).not.toContainText("\\u0060");
    const folder = page.locator('.entry[data-path="nested"]');
    const file = page.locator('.entry[data-path="nested/one.ts"]');
    await folder.press("ArrowRight");
    await folder.press("ArrowRight");
    await expect(file).toBeFocused();
    await file.press("ArrowLeft");
    await expect(folder).toBeFocused();

    await file.press("Shift+F10");
    const menu = page.locator(".file-menu:popover-open");
    await expect(menu.getByRole("menuitem").first()).toBeFocused();
    await page.keyboard.press("End");
    await expect(menu.getByRole("menuitem").last()).toBeFocused();
    await page.keyboard.press("Escape");
    await expect(menu).toHaveCount(0);
    await expect(file).toBeFocused();
    const filter = page.getByRole("textbox", { name: "Filter files" });
    await file.click({ button: "right" });
    await expect(menu).toBeVisible();
    await filter.click();
    await expect(menu).toHaveCount(0);
    await expect(filter).toBeFocused();
    await filter.fill("not-here");
    await expect(page.locator(".explorer .tree")).toContainText("No files found");
    await filter.press("Escape");
    await expect(filter).toHaveValue("");

    await file.click();
    const tab = page.getByRole("tab", { name: "one.ts" });
    await expect(page.locator(".monaco-editor .view-lines").first()).toContainText("specimen");
    await tab.press("Shift+F10");
    const actions = page.locator(".tab-menu:popover-open");
    await expect(actions.getByRole("menuitem").first()).toBeFocused();
    await expect(actions.getByRole("menuitem", { name: "Close others" })).toBeDisabled();
    await page.keyboard.press("Escape");
    await expect(tab).toBeFocused();

    await page.locator(".agent-trigger").click();
    const groups = page.locator(".ide-menu [aria-haspopup]");
    await groups.first().press("ArrowUp");
    const commands = page.locator(".ide-menu-popover:popover-open");
    await expect(commands.getByRole("menuitem").last()).toBeFocused();
    await page.keyboard.press("ArrowRight");
    await expect(groups.nth(1)).toHaveAttribute("aria-expanded", "true");
    await expect(commands.getByRole("menuitem").first()).toBeFocused();
    await page.keyboard.press("Escape");
    await expect(groups.nth(1)).toBeFocused();
    await page.locator(".agent-trigger").click();

    await resize(h, 937, 548);
    await page.emulateMedia({ reducedMotion: "reduce" });
    await page.keyboard.press("ControlOrMeta+Shift+f");
    const query = page.locator("#project-query");
    await expect(query).toBeFocused();
    await expect(query).toBeInViewport();
    await query.fill("specimen");
    await query.press("Enter");
    await expect(page.locator(".search-results")).toContainText("one.ts");
    await query.fill("new query");
    await expect(page.locator(".search-results")).not.toContainText("one.ts");
    await query.press("Escape");
    await expect(query).toBeHidden();
    await expect(page.locator("#ide-tab-search")).toBeFocused();
  } finally {
    await h.close();
  }
});

test("terminal menu, find bar and rename stay scoped to the active tab", async () => {
  const h = await launchApp({ locale: "en" });
  const { page } = h;
  try {
    await resize(h, 1180, 640);
    await page.getByRole("button", { name: "IDE", exact: true }).click();
    await page.locator(".ide-output").waitFor({ state: "attached" });
    await page.keyboard.press("ControlOrMeta+Backquote");
    const dock = page.locator(".ide-output");
    const host = dock.locator(".term-viewport:not([hidden]) .terminal-host");
    const input = host.locator(".xterm-helper-textarea");
    await input.focus();
    await input.press("Shift+F10");
    const menu = dock.locator(".term-menu:popover-open");
    await expect(menu.getByRole("menuitem", { name: "Paste", exact: false })).toBeFocused();
    await page.keyboard.press("End");
    await expect(menu.getByRole("menuitem").last()).toBeFocused();
    await page.keyboard.press("Escape");
    await expect(menu).toHaveCount(0);
    await expect(input).toBeFocused();
    await host.click({ button: "right" });
    await expect(menu).toBeInViewport({ ratio: 1 });
    await menu.getByRole("menuitem", { name: "Find in terminal", exact: false }).click();
    const find = dock.locator(".term-find input:visible");
    await expect(find).toBeFocused();
    await find.fill("one");
    await dock.locator(".term-find [aria-pressed]").click();
    await page.keyboard.press("Escape");
    await expect(find).toHaveCount(0);
    await expect(input).toBeFocused();

    await dock.getByRole("button", { name: "Find in terminal", exact: true }).click();
    await expect(find).toBeFocused();
    await dock.getByRole("button", { name: "New terminal" }).click();
    const tabs = dock.locator(".term-tab-select");
    await expect(tabs).toHaveCount(2);
    await expect(find).toHaveCount(0);
    await tabs.last().press("Home");
    await expect(tabs.first()).toBeFocused();
    await expect(tabs.first()).toHaveAttribute("aria-selected", "true");
    await expect(find).toHaveValue("one");
    await tabs.first().press("F2");
    const rename = dock.locator(".term-tab-rename");
    await expect(rename).toBeFocused();
    await rename.fill("do not save");
    await rename.press("Escape");
    await expect(tabs.first()).toBeFocused();
    await expect(tabs.first()).not.toContainText("do not save");
    await tabs.first().press("End");
    await expect(tabs.last()).toBeFocused();
    await expect(find).toHaveCount(0);
  } finally {
    await h.close();
  }
});

test("review options wrap, scroll independently and return focus when dismissed", async () => {
  const h = await launchApp({
    locale: "uk",
    firstCalls: [],
    reply: '{"areas":[],"lenses":[],"sessions":[]}',
  });
  const { page } = h;
  try {
    await resize(h, 1180, 640);
    await page.locator(".side-action--review").click();
    const panel = page.locator(".review-panel");
    const scope = panel.locator(".review-step .rv-segmented-stop");
    await scope.first().press("ArrowDown");
    await expect(scope.last()).toBeFocused();
    await expect(panel.locator(".review-brief-input")).toBeVisible();
    await page.keyboard.press("ArrowDown");
    await expect(scope.first()).toBeFocused();
    const settings = panel.locator(".review-tune-toggle");
    await settings.click();
    const modes = panel.locator(".review-tune [role=radio]");
    await expect(modes.first()).toBeFocused();
    await modes.first().press("End");
    await expect(modes.last()).toBeFocused();
    await page.keyboard.press("ArrowDown");
    await expect(modes.first()).toBeFocused();
    await page.keyboard.press("ArrowUp");
    await expect(modes.last()).toBeFocused();
    await expect(settings).toBeInViewport({ ratio: 1 });
    expect(
      await panel
        .locator(".rv-segmented-label")
        .evaluateAll((items) =>
          items.every(
            (item) =>
              item.scrollWidth <= item.clientWidth + 1 &&
              item.scrollHeight <= item.clientHeight + 1,
          ),
        ),
    ).toBe(true);
    await page.keyboard.press("Escape");
    await expect(settings).toBeFocused();
    await expect(modes).toHaveCount(0);
    const add = panel.locator(".review-board .review-key.is-quiet").last();
    await add.click();
    const field = panel.locator(".review-lens-form input");
    await expect(field).toBeFocused();
    await field.press("Escape");
    await expect(add).toBeFocused();
    await expect(panel.locator(".review-start-main")).toBeInViewport({ ratio: 1 });
  } finally {
    await h.close();
  }
});
