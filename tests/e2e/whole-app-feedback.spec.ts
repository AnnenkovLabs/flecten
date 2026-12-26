import { expect, type Locator, test } from "@playwright/test";
import { launchApp } from "./fixtures";
import { hiddenScreenshot } from "./hidden-screenshot";

function contrast(locator: Locator, backgroundFromParent = false) {
  return locator.evaluate((node, search) => {
    const canvas = document.createElement("canvas");
    canvas.width = canvas.height = 1;
    const context = canvas.getContext("2d");
    if (!context) throw new Error("Could not sample computed colors");
    const luminance = (paint: string) => {
      context.clearRect(0, 0, 1, 1);
      context.fillStyle = paint;
      context.fillRect(0, 0, 1, 1);
      const rgba = context.getImageData(0, 0, 1, 1).data;
      if (rgba[3] !== 255) throw new Error(`Expected an opaque field, got ${paint}`);
      const [red = 0, green = 0, blue = 0] = Array.from(rgba).map((value) => {
        const x = value / 255;
        return x <= 0.04045 ? x / 12.92 : ((x + 0.055) / 1.055) ** 2.4;
      });
      return 0.2126 * red + 0.7152 * green + 0.0722 * blue;
    };
    const foreground = luminance(getComputedStyle(node).color);
    const background = luminance(
      getComputedStyle(search && node.parentElement ? node.parentElement : node).backgroundColor,
    );
    return (Math.max(foreground, background) + 0.05) / (Math.min(foreground, background) + 0.05);
  }, backgroundFromParent);
}

test("workspaces without a composer still display background errors", async () => {
  const h = await launchApp({ locale: "en" });
  try {
    const { page, app } = h;
    await page.emulateMedia({ reducedMotion: "reduce" });
    for (const surface of ["Kanban", "Code review", "Twin"]) {
      await page.getByRole("button", { name: surface, exact: true }).click();
      const message = `${surface} background call failed`;
      await app.evaluate(({ BrowserWindow }, text) => {
        BrowserWindow.getAllWindows()[0]?.webContents.send("agent:event", {
          type: "error",
          code: "provider_failed",
          sessionId: "s_background",
          message: text,
        });
      }, message);
      const notice = page.getByRole("alert").filter({ hasText: message });
      await expect(notice).toHaveCount(1);
      await expect(notice).toBeInViewport();
      await notice.locator("..").getByRole("button", { name: "Dismiss notification" }).click();
      await expect(notice).toHaveCount(0);
      // Kanban opens Atlas, which has its own navigation instead of the sidebar.
      await page.getByRole("button", { name: "Agent", exact: true }).click();
    }
    expect(h.consoleErrors).toEqual([]);
  } finally {
    await h.close();
  }
});

test("notifications wait below a native dialog instead of expiring unseen", async () => {
  const h = await launchApp({ locale: "en" });
  try {
    const { page, app } = h;
    await page.emulateMedia({ reducedMotion: "reduce" });
    await page.locator(".side-user button.user-settings").click();
    await expect(page.locator("dialog.settings-dialog")).toBeVisible();
    const message = "A background task failed while settings was open";
    await app.evaluate(({ BrowserWindow }, text) => {
      BrowserWindow.getAllWindows()[0]?.webContents.send("agent:event", {
        type: "error",
        code: "provider_failed",
        sessionId: "s_background",
        message: text,
      });
    }, message);
    const toast = page.locator(".toast").filter({ hasText: message });
    await expect(toast).toBeAttached();
    await expect(toast).toBeHidden();
    // The normal error timeout is six seconds.
    await page.waitForTimeout(6200);
    await expect(toast).toBeAttached();
    await page.keyboard.press("Escape");
    await expect(toast).toBeVisible();
  } finally {
    await h.close();
  }
});

test("Daylight fields and search keep typed settings readable", async () => {
  const h = await launchApp({ locale: "en" });
  try {
    const { page } = h;
    await page.emulateMedia({ reducedMotion: "reduce" });
    await page.setViewportSize({ width: 1180, height: 640 });
    await page.locator(".side-user button.user-settings").click();
    const settings = page.locator("dialog.settings-dialog");
    for (const theme of ["default", "minimalism", "flexure", "obsidian-prism"]) {
      await settings.getByRole("button", { name: "Themes", exact: true }).click();
      await settings.locator(`[data-theme-option="${theme}"]`).click();
      const palette = settings.getByRole("button", { name: "Daylight", exact: true });
      await palette.click();
      await expect(palette).toHaveAttribute("aria-pressed", "true");
      const search = settings.locator(".st-search input");
      await expect(search).toBeVisible();
      expect(await contrast(search, true)).toBeGreaterThanOrEqual(4.5);
      await settings.getByRole("button", { name: "Providers", exact: true }).click();
      const input = settings.locator("input.st-input:visible").first();
      await expect(input).toBeVisible();
      expect(await contrast(input)).toBeGreaterThanOrEqual(4.5);
      await hiddenScreenshot(h, test.info().outputPath(`daylight-${theme}.png`));
      await settings.locator(".rail-back").click();
    }

    await page.emulateMedia({ forcedColors: "active" });
    await settings.getByRole("button", { name: "About", exact: true }).click();
    const switchInput = settings.locator("label.st-switch input:not(:disabled)").first();
    const switchTrack = settings
      .locator("label.st-switch:has(input:not(:disabled)) .st-switch-track")
      .first();
    await expect(switchTrack).toBeVisible();
    const checked = await switchInput.isChecked();
    const state = () =>
      switchTrack.evaluate((node) => ({
        background: getComputedStyle(node).backgroundColor,
        knob: getComputedStyle(node, "::after").backgroundColor,
        position: getComputedStyle(node, "::after").transform,
      }));
    const before = await state();
    expect(before.background).not.toBe(before.knob);
    await switchInput.press("Space");
    const checkedAfter = await switchInput.isChecked();
    expect(checkedAfter).not.toBe(checked);
    await expect.poll(state).not.toEqual(before);
    const after = await state();
    expect(after.background).not.toBe(after.knob);

    await page.emulateMedia({ forcedColors: "none", reducedMotion: "no-preference" });
    await settings.getByRole("button", { name: "Close", exact: true }).click();
    await page.setViewportSize({ width: 944, height: 512 });
    await expect(page.locator(".prism-studio")).toHaveCount(0);
    await expect(page.locator(".composer-primary.send")).toBeInViewport({ ratio: 1 });
    const canvas = page.locator(".prism-companions-canvas");
    await expect(canvas).toBeVisible();
    const companions = page.locator(".prism-companions");
    await expect(companions).toHaveAttribute("data-animating", "true");
    await page.emulateMedia({ reducedMotion: "reduce" });
    await expect(companions).toHaveAttribute("data-animating", "false");
    await page.getByRole("button", { name: "Clawd", exact: true }).press("Enter");
    await expect(companions).toHaveAttribute("data-animating", "false");
    expect(h.consoleErrors).toEqual([]);
  } finally {
    await h.close();
  }
});

test("Escape in a side workspace never stops the hidden conversation", async () => {
  const h = await launchApp({ locale: "en", holdSummary: true });
  try {
    const { page } = h;
    await page.locator("#prompt").fill("Read README and summarize");
    await page.locator("#prompt").press("Enter");
    await expect(page.getByRole("status", { name: "Preparing summary" })).toBeVisible();
    const stop = page.locator(".task-workspace .composer-primary.stop");
    await expect(stop).toHaveAccessibleName("Stop");
    const kanban = page.getByRole("button", { name: "Kanban", exact: true });
    await kanban.click();
    await page.keyboard.press("Escape");
    await page.keyboard.press("Escape");
    await page.getByRole("button", { name: "Agent", exact: true }).click();
    await expect(stop).toHaveCount(1);
    await expect(stop).toHaveAttribute("aria-label", "Stop");
    await h.releaseSummary();
  } finally {
    await h.close();
  }
});
