import { mkdir, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { expect, test } from "@playwright/test";
import { launchApp } from "./fixtures";
import { hiddenScreenshot } from "./hidden-screenshot";

test("a broad folder loads without a partial-index banner and still lets you open a project folder", async () => {
  const h = await launchApp({ locale: "en" });
  try {
    const { page } = h;
    const dataset = join(h.cwd, "project-data");
    const project = join(h.cwd, "focused-project");
    await Promise.all([mkdir(dataset), mkdir(project)]);
    await writeFile(join(project, "focused.txt"), "small project");
    for (let start = 0; start < 5_001; start += 128) {
      await Promise.all(
        Array.from({ length: Math.min(128, 5_001 - start) }, (_, offset) =>
          writeFile(join(dataset, `record-${String(start + offset).padStart(5, "0")}.txt`), "data"),
        ),
      );
    }
    await page.emulateMedia({ reducedMotion: "reduce" });
    await page
      .getByRole("group", { name: "Work mode" })
      .getByRole("button", { name: "IDE", exact: true })
      .click();
    const explorer = page.locator(".explorer");
    await expect(explorer.locator(".entry").first()).toBeVisible();
    await expect(explorer.locator(".file-limit")).toHaveCount(0);
    await expect(explorer).not.toContainText("Only part of this folder is shown");
    const choose = explorer.getByRole("button", { name: "Open project folder", exact: true });
    await expect(choose).toBeEnabled();
    const partial = "Only part of this folder is shown. Open a subfolder to see more files.";
    const indicator = choose.locator(".index-indicator");
    await expect(indicator).toBeVisible();
    const filter = explorer.getByRole("textbox", { name: "Filter files" });
    await expect(filter).toHaveAccessibleDescription(partial);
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
      await expect(explorer).toBeVisible();
      const geometry = await explorer.evaluate((element) => {
        const rect = element.getBoundingClientRect();
        return {
          horizontal: document.documentElement.scrollWidth - innerWidth,
          vertical: document.documentElement.scrollHeight - innerHeight,
          right: rect.right,
          bottom: rect.bottom,
          localOverflow: element.scrollWidth - element.clientWidth,
        };
      });
      expect(geometry.horizontal).toBeLessThanOrEqual(1);
      expect(geometry.vertical).toBeLessThanOrEqual(1);
      expect(geometry.localOverflow).toBeLessThanOrEqual(1);
      expect(geometry.right).toBeLessThanOrEqual(width);
      expect(geometry.bottom).toBeLessThanOrEqual(height);
      await hiddenScreenshot(h, test.info().outputPath(`broad-folder-${width}x${height}.png`));
    }
    await choose.hover();
    await expect(page.getByRole("tooltip")).toContainText(partial);
    await filter.fill("not-in-this-index");
    await expect(explorer.getByRole("status")).toHaveText(partial);
    await expect(explorer).not.toContainText("No files found.");
    await h.app.evaluate(({ dialog }, path) => {
      dialog.showOpenDialog = async () => ({ canceled: false, filePaths: [path] });
    }, project);
    await choose.focus();
    await expect(choose).toBeFocused();
    await choose.press("Enter");
    const trust = page.getByRole("dialog", { name: "Do you trust this folder?" });
    await expect(trust).toContainText(project);
    await trust.getByRole("button", { name: "Trust folder", exact: true }).click();
    await expect(trust).toHaveCount(0);
    await expect(filter).toHaveValue("");
    await expect(explorer.locator('.entry[data-path="focused.txt"]')).toBeVisible();
    await expect(indicator).toHaveCount(0);
    await expect(filter).toHaveAccessibleDescription("");
    await expect(explorer).not.toContainText(partial);
    await expect(explorer.locator(".file-limit")).toHaveCount(0);
    expect(h.consoleErrors).toEqual([]);
  } finally {
    await h.close();
  }
});
