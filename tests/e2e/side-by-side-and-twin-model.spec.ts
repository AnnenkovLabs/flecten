import { readdir } from "node:fs/promises";
import { join } from "node:path";
import { expect, test } from "@playwright/test";
import type { TwinActivityEvent } from "../../shared/twin-activity";
import { environmentProblem, launchApp } from "./fixtures";

test("Twin model setting, side-by-side dock, and perched Twin render cleanly at 1480x940 and 1180x640", async () => {
  const problem = environmentProblem();
  test.skip(Boolean(problem), problem);

  const h = await launchApp({
    locale: "en",
    reply: "Implemented the requested changes.",
    models: {
      "e2e-model": { context: 131072, output: 4096, tools: true, reasoning: false },
      "twin-helper": { context: 131072, output: 4096, tools: true, reasoning: true },
    },
  });

  try {
    const { page } = h;
    await h.app.evaluate(
      ({ BrowserWindow }, size) =>
        BrowserWindow.getAllWindows()[0]?.setContentSize(size.width, size.height),
      { width: 1480, height: 940 },
    );
    await page.setViewportSize({ width: 1480, height: 940 });

    // 1. Settings -> Models -> Twin model
    await page.getByRole("button", { name: "Settings" }).first().click();
    await page.getByRole("button", { name: "Models", exact: true }).click();
    const twinHeading = page.getByRole("heading", { name: "Twin", exact: true });
    await expect(twinHeading).toBeVisible();
    await twinHeading.scrollIntoViewIfNeeded();
    await expect(page.getByText("Twin model", { exact: true })).toBeVisible();
    await page.screenshot({ path: test.info().outputPath("models-twin-1480.png") });
    await page.keyboard.press("Escape");

    // 2. Start a conversation so header, side-by-side dock, and perched Twin are active
    await page.locator("#prompt").fill("Check the workspace status.");
    await page.locator("#prompt").press("Enter");
    await expect(page.locator(".run-check")).toBeVisible();

    const sessions = await readdir(join(h.cwd, ".flecten/sessions"), { withFileTypes: true });
    const sessionId = sessions.find((entry) => entry.isDirectory())?.name;
    if (!sessionId) throw new Error("No task session created");

    // 3. Emit an error activity so Twin sits perched on the composer with worried emotion
    const errorEvent: TwinActivityEvent = {
      type: "twin.activity",
      sessionId,
      activity: {
        phase: "final",
        state: "error",
        emotion: "calm",
        voice: 'provider returned 401: {"type":"error","message":"invalid x-api-key"}',
        instructions: "",
        entryIds: [],
        corrections: 1,
        provider: "anthropic",
        model: "claude-sonnet",
      },
    };
    await h.app.evaluate(({ BrowserWindow }, payload) => {
      BrowserWindow.getAllWindows()[0]?.webContents.send("agent:event", payload);
    }, errorEvent);

    const work = page.getByTestId("twin-work");
    await expect(work).toBeVisible();
    const twinCanvas = work.locator("canvas");
    await expect(twinCanvas).toHaveAttribute("data-emotion", "worried");
    await expect(twinCanvas).toHaveAttribute("data-seated", "true");
    await expect(twinCanvas).toHaveAttribute("data-active", "true");
    const firstFrame = Number(await twinCanvas.getAttribute("data-frame"));
    await expect
      .poll(async () => Number(await twinCanvas.getAttribute("data-frame")))
      .toBeGreaterThan(firstFrame + 1);

    const trigger = work.locator(".twin-perch-trigger");
    const beforeHover = await trigger.boundingBox();
    expect(beforeHover?.width ?? 0).toBeGreaterThanOrEqual(92);
    expect(beforeHover?.height ?? 0).toBeGreaterThanOrEqual(92);
    await trigger.hover();
    const afterHover = await trigger.boundingBox();
    expect(afterHover?.y).toBe(beforeHover?.y);

    // 4. Enable Side by side mode and verify no duplicate header controls
    await page.getByRole("button", { name: "More", exact: true }).click();
    await page.getByRole("menuitem", { name: "Conversation and panel side by side" }).click();
    const dockBar = page.getByTestId("right-dock-bar");
    await expect(dockBar).toBeVisible();
    const mainHeader = page.locator('[data-harness-region="header"]');
    await expect(mainHeader.getByRole("button", { name: "Hide right panel" })).toHaveCount(0);
    await expect(mainHeader.locator("[data-dock-trigger]")).toHaveCount(0);

    // Add Terminal via the dock bar + menu
    await dockBar.getByRole("button", { name: "Open a panel" }).click();
    await page.getByRole("menuitem", { name: "Terminal" }).click();
    await expect(dockBar.locator('[data-dock-tab="terminal"]')).toBeVisible();
    await expect(dockBar.locator('[data-dock-tab="changes"]')).toBeVisible();
    const terminalTab = dockBar.getByRole("tab", { name: "Terminal", exact: true });
    const changesTab = dockBar.getByRole("tab", { name: "Changes" });
    await expect(terminalTab).toBeFocused();
    await terminalTab.press("Home");
    await expect(changesTab).toBeFocused();
    await expect(changesTab).toHaveAttribute("aria-selected", "true");
    await expect(page.locator("#pane-changes")).toHaveAttribute(
      "aria-labelledby",
      "dock-tab-changes",
    );
    await changesTab.press("End");
    await expect(terminalTab).toBeFocused();

    // Capture Side-by-Side + perched Twin (resting) at 1480x940
    await page.screenshot({ path: test.info().outputPath("side-by-side-perched-1480.png") });

    // Click perched Twin to open details popover and capture
    await trigger.click();
    await expect(page.getByTestId("twin-popover")).toBeVisible();
    await expect(page.getByRole("button", { name: "Configure Twin model" })).toBeVisible();
    await page.screenshot({ path: test.info().outputPath("side-by-side-popover-1480.png") });

    // Close popover via Escape, maximize/restore, and collapse/reopen right dock cleanly
    await page.keyboard.press("Escape");
    await expect(page.getByTestId("twin-popover")).toHaveCount(0);
    await dockBar.getByRole("button", { name: "Maximize panel" }).click();
    await expect(dockBar.getByRole("button", { name: "Restore panel size" })).toBeVisible();
    await dockBar.getByRole("button", { name: "Restore panel size" }).click();
    await dockBar.getByRole("button", { name: "Hide right panel" }).click();
    await expect(dockBar).toBeHidden();
    await mainHeader.getByRole("button", { name: "Show right panel" }).click();
    await expect(dockBar).toBeVisible();

    // Resize to 1180x640 -> split collapses cleanly to full-width tabbed view; perched Twin stays intact
    await h.app.evaluate(
      ({ BrowserWindow }, size) =>
        BrowserWindow.getAllWindows()[0]?.setContentSize(size.width, size.height),
      { width: 1180, height: 640 },
    );
    await page.setViewportSize({ width: 1180, height: 640 });
    await expect(dockBar).toHaveCount(0);
    await expect(work).toBeVisible();
    await page.screenshot({ path: test.info().outputPath("collapsed-1180.png") });

    await work.locator(".twin-perch-trigger").click();
    await expect(page.getByTestId("twin-popover")).toBeVisible();
    await page.screenshot({ path: test.info().outputPath("popover-1180.png") });

    expect(h.consoleErrors).toEqual([]);
  } finally {
    await h.close();
  }
});
