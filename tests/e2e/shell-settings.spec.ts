import { readFile } from "node:fs/promises";
import { join } from "node:path";
import { expect, test } from "@playwright/test";
import { chooseSelect } from "./custom-select";
import { environmentProblem, launchApp } from "./fixtures";

test("shell setting uses an adaptive dropdown with detected shells and custom path", async () => {
  const problem = environmentProblem();
  test.skip(Boolean(problem), problem);
  const h = await launchApp({ directory: "flecten-e2e-shell-settings", locale: "en" });
  try {
    const { page } = h;
    const configPath = join(h.cwd, "flecten.config.json");
    await page.getByRole("button", { name: "Settings", exact: true }).click();
    const dialog = page.locator("dialog.settings-dialog");
    await expect(dialog).toBeVisible();
    await dialog.getByRole("button", { name: "Terminal and tools", exact: true }).click();
    await expect(dialog.locator("#settings-tools")).toBeVisible();

    const shellSelect = dialog.getByRole("combobox", { name: "Shell", exact: true });
    await expect(shellSelect).toBeVisible();
    await expect(shellSelect).toHaveAttribute("value", "");

    // Open dropdown and verify System default, at least one detected host shell, and Custom path.
    await shellSelect.click();
    const listbox = page.getByRole("listbox", { name: "Shell", exact: true });
    await expect(listbox).toBeVisible();
    const optionValues = await listbox
      .locator('[role="option"]')
      .evaluateAll((nodes) => nodes.map((node) => node.getAttribute("data-value") ?? ""));
    expect(optionValues[0]).toBe("");
    expect(optionValues.at(-1)).toBe("__custom__");
    const detectedShell = optionValues.find((value) => value !== "" && value !== "__custom__");
    expect(detectedShell).toBeTruthy();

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
      await expect(listbox).toBeVisible();
      const overflow = await dialog.evaluate((element) => ({
        width: element.scrollWidth,
        client: element.clientWidth,
      }));
      expect(overflow.width).toBeLessThanOrEqual(overflow.client + 1);
      await page.screenshot({
        path: test.info().outputPath(`shell-dropdown-${width}x${height}.png`),
      });
    }

    // Close dropdown by picking a detected shell, save, and verify config persistence.
    await page.keyboard.press("Escape");
    await chooseSelect(shellSelect, detectedShell ?? "");
    const save = dialog.getByRole("button", { name: "Save", exact: true });
    await expect(save).toBeEnabled();
    await save.click();
    await expect(dialog.getByText("Saved", { exact: true })).toBeVisible();
    const savedDetected = JSON.parse(await readFile(configPath, "utf8"));
    expect(savedDetected.terminal.shell).toBe(detectedShell);

    // Switch to Custom path, enter a custom path, inspect visually, save, and verify persistence after reload.
    await chooseSelect(shellSelect, "__custom__");
    const customInput = dialog.getByRole("textbox", { name: "Shell path", exact: true });
    await expect(customInput).toBeVisible();
    await customInput.fill("/opt/custom/mysh");
    await page.screenshot({ path: test.info().outputPath("shell-custom-1180x640.png") });
    await save.click();
    await expect(dialog.getByText("Saved", { exact: true })).toBeVisible();
    const savedCustom = JSON.parse(await readFile(configPath, "utf8"));
    expect(savedCustom.terminal.shell).toBe("/opt/custom/mysh");

    await dialog.getByRole("button", { name: "Close", exact: true }).click();
    await page.reload();
    await page.getByRole("button", { name: "Settings", exact: true }).click();
    await dialog.getByRole("button", { name: "Terminal and tools", exact: true }).click();
    await expect(dialog.getByRole("combobox", { name: "Shell", exact: true })).toHaveAttribute(
      "value",
      "__custom__",
    );
    await expect(dialog.getByRole("textbox", { name: "Shell path", exact: true })).toHaveValue(
      "/opt/custom/mysh",
    );
    expect(h.consoleErrors).toEqual([]);
  } finally {
    await h.close();
  }
});
