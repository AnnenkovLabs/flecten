import { mkdir } from "node:fs/promises";
import { join } from "node:path";
import { expect, test } from "@playwright/test";
import type { AgentEvent } from "../../ui/src/lib/agent-protocol";
import { launchApp } from "./fixtures";
import { hiddenScreenshot } from "./hidden-screenshot";

test("header and sidebar show live work, shared stop controls and compact outcomes", async () => {
  const h = await launchApp({ locale: "en", holdSummary: true });
  const { page, app } = h;
  const out = join(process.cwd(), ".flecten/tool-ux");
  try {
    await mkdir(out, { recursive: true });
    await page.emulateMedia({ reducedMotion: "no-preference" });
    const events: AgentEvent[] = [];
    await page.exposeFunction("captureSession", (event: AgentEvent) => events.push(event));
    await page.evaluate(() => {
      const host = window as unknown as { captureSession(event: unknown): Promise<void> };
      window.desktop?.agent?.onEvent((event) => {
        if (event.type === "session.state") void host.captureSession(event);
      });
    });
    const prompt = page.locator("#prompt");
    await prompt.fill("Check the project documentation");
    await prompt.press("Enter");
    await expect(page.getByRole("status", { name: "Preparing summary" })).toBeVisible();
    const header = page.locator(".main-head .session-indicator");
    const sidebar = page.locator(".sidebar .task-row .task-status");
    const control = header.getByRole("button");
    await expect(page.locator(".title-line > .session-indicator + h1")).toBeVisible();
    await expect(control).toHaveAccessibleName("Stop after the current step");
    await expect(sidebar.locator(".task-wave")).toBeVisible();
    const waves = page.locator(".task-wave");
    await expect(waves).toHaveCount(2);
    for (const wave of await waves.all()) {
      const animations = await wave.evaluate((el) =>
        el.getAnimations({ subtree: true }).map((animation) => {
          animation.playbackRate = 0.1;
          return animation.playState;
        }),
      );
      expect(animations).toEqual(["running", "running", "running", "running"]);
    }
    for (const [width, height] of [
      [1480, 940],
      [1180, 640],
    ] as const) {
      await page.setViewportSize({ width, height });
      await hiddenScreenshot(h, join(out, `task-working-${width}.png`));
    }
    await page.emulateMedia({ reducedMotion: "reduce" });
    await expect
      .poll(() =>
        waves.evaluateAll(
          (nodes) => nodes.flatMap((el) => el.getAnimations({ subtree: true })).length,
        ),
      )
      .toBe(0);
    await page.locator('[data-tab="changes"]').click();
    const title = page.locator(".title-line h1");
    const left = (await title.boundingBox())?.x;
    await control.hover();
    await expect(header.locator(".stop-square")).toHaveCSS("opacity", "1");
    await page.mouse.move(1, 1);
    await page.locator('[data-tab="changes"]').press("Shift+Tab");
    await expect(control).toBeFocused();
    await expect(header.locator(".stop-square")).toHaveCSS("opacity", "1");
    await control.press("Enter");
    await expect(control).toHaveAccessibleName("Force stop agent");
    await expect(control).toBeEnabled();
    await control.click();
    await expect(header).toHaveAttribute("data-status", "stopped");
    await expect(sidebar).toHaveClass(/stopped/);
    await expect(control).toHaveCount(0);
    expect((await title.boundingBox())?.x).toBe(left);
    await hiddenScreenshot(h, join(out, "task-stopped.png"));
    await page.locator('[data-tab="thread"]').click();
    await h.releaseSummary();
    await page
      .locator(".composer-bar")
      .getByRole("button", { name: "Continue", exact: true })
      .click();
    await expect(sidebar).toHaveClass(/done/);
    await expect(header).toHaveAttribute("data-status", "done");
    await expect(header.locator("svg")).toBeVisible();
    await hiddenScreenshot(h, join(out, "task-done.png"));
    const state = events.at(-1);
    if (state?.type !== "session.state") throw new Error("Missing session state");
    await app.evaluate(
      ({ BrowserWindow }, event) => {
        BrowserWindow.getAllWindows()[0]?.webContents.send("agent:event", event);
      },
      {
        ...state,
        state: {
          ...state.state,
          phase: "failed",
          running: false,
          revision: state.state.revision + 1,
        },
      },
    );
    await expect(header).toHaveAttribute("data-status", "error");
    await expect(header.locator("svg")).toBeVisible();
    expect(h.consoleErrors).toEqual([]);
  } finally {
    await h.close();
  }
});
