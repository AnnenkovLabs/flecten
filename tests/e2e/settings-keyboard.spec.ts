import { expect, test } from "@playwright/test";
import { chooseSelect } from "./custom-select";
import { launchApp } from "./fixtures";

test("settings search, provider tabs and confirmations keep a keyboard path", async () => {
  const h = await launchApp({
    locale: "en",
    models: {
      "e2e-model": { name: "Current model", tools: true },
      other: { name: "Another model", tools: true },
    },
  });
  try {
    const { page } = h;
    await page.emulateMedia({ reducedMotion: "no-preference" });
    const opener = page.getByRole("button", { name: "Settings", exact: true });
    await opener.click();
    const settings = page.locator("dialog.settings-dialog");
    const search = settings.getByLabel("Search sections and fields");
    await search.fill("nonexistent-section");
    await expect(settings.locator(".rail-empty")).toHaveRole("status");
    await settings.getByRole("button", { name: "Clear search" }).click();
    await expect(search).toBeFocused();
    await search.press("ArrowDown");
    const general = settings.getByRole("button", { name: "General", exact: true });
    await expect(general).toBeFocused();
    await page.keyboard.press("ArrowRight");
    await expect(settings.getByRole("combobox", { name: "Interface language" })).toBeFocused();
    await search.fill("Models");
    await search.press("Enter");
    const models = settings.locator(".section-main[aria-current=true]");
    await expect(models).toBeFocused();
    await expect(models).toHaveText("Models");
    const engine = settings.getByRole("combobox", { name: "Active search provider" });
    await engine.scrollIntoViewIfNeeded();
    await engine.press("ArrowDown");
    const list = page.getByRole("listbox", { name: "Active search provider" });
    await expect(list.getByRole("option", { selected: true })).toBeFocused();
    await page.keyboard.press("Home");
    await expect(list.getByRole("option").first()).toBeFocused();
    await page.keyboard.press("Escape");
    await expect(engine).toBeFocused();

    await search.fill("Providers");
    await search.press("Enter");
    await expect(settings.locator(".provider-mode-tab.current")).toBeFocused();
    await settings.getByRole("button", { name: "Web search", exact: true }).click();
    const webSearch = settings.getByLabel("Search web providers");
    await webSearch.fill("Tavily");
    await webSearch.press("Escape");
    await expect(webSearch).toHaveValue("");
    await expect(webSearch).toBeFocused();
    await settings.getByRole("tab", { name: "Connection" }).press("ArrowRight");
    const options = settings.getByRole("tab", { name: "Search options" });
    await expect(options).toBeFocused();
    await expect(settings.getByRole("tabpanel", { name: "Search options" })).toBeVisible();

    await settings.locator(".provider-mode-tab").first().click();
    await settings.getByRole("tab", { name: "Connection" }).press("ArrowRight");
    const findModel = settings.getByLabel("Search models", { exact: true });
    await findModel.fill("Another");
    await findModel.press("ArrowDown");
    const row = settings.locator(".model-main");
    await expect(row).toBeFocused();
    await page.keyboard.press("Enter");
    const sheet = page.locator("dialog.model-sheet");
    const remove = sheet.getByRole("button", { name: "Delete model", exact: true });
    await remove.click();
    await expect(sheet.getByRole("button", { name: "Cancel" })).toBeFocused();
    await page.keyboard.press("Escape");
    await expect(remove).toBeFocused();
    await page.keyboard.press("Escape");
    await expect(row).toBeFocused();
    await settings.locator(".rail-back").click();
    await expect(models).toBeFocused();

    await general.click();
    await chooseSelect(
      settings.getByRole("combobox", { name: "Send message", exact: true }),
      "modifier-enter",
    );
    const close = settings.getByRole("button", { name: "Close", exact: true });
    await close.click();
    await expect(settings.getByRole("button", { name: "Stay" })).toBeFocused();
    await page.keyboard.press("Escape");
    await expect(close).toBeFocused();
    await close.press("Enter");
    await settings.getByRole("button", { name: "Don't save" }).click();
    await expect(settings).toHaveCount(0);
    await expect(opener).toBeFocused();
    expect(h.consoleErrors).toEqual([]);
  } finally {
    await h.close();
  }
});
