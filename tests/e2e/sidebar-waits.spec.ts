import { mkdir, mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { expect, test } from "@playwright/test";
import { readDaemonRecord } from "../../shared/daemon-protocol.cjs";
import { setProjectTrust } from "../../shared/project-index.cjs";
import { DaemonClient } from "../../src/daemon/client";
import { launchApp } from "./fixtures";
import { hiddenScreenshot } from "./hidden-screenshot";

for (const kind of ["question", "approval"] as const) {
  test(`a parked ${kind} notifies without showing a decision in the other workspace`, async () => {
    const root = await mkdtemp(join(tmpdir(), "flecten-parked-wait-"));
    const profile = join(root, "profile");
    const atlas = join(root, "Atlas");
    const ask = kind === "question";
    const detail = ask ? "Private choice for the standalone chat?" : "printf private-approval";
    const call = ask
      ? { name: "ask", arguments: { questions: [{ header: "Choice", question: detail }] } }
      : { name: "bash", arguments: { command: detail } };
    const notice = ask ? "Waiting for your answer" : "Awaiting approval";
    try {
      await mkdir(atlas);
      setProjectTrust(profile, atlas, "trusted");
      const h = await launchApp({
        locale: "en",
        projectless: true,
        appProfile: true,
        userData: profile,
        firstCalls: [call],
        reply: "All set.",
      });
      try {
        const { page } = h;
        // A random drawer reveal can cover the rows when screenshots are captured.
        await page.emulateMedia({ reducedMotion: "reduce" });
        const prompt = page.locator("#prompt");
        const dock = page.locator(ask ? ".q-dock" : "section.approval:not(.is-settled)");
        const rows = page.locator(".standalone-tasks .task-row");
        await expect(page.locator(".composer-bar")).toContainText("E2E Mock");
        await prompt.fill("First request");
        await prompt.press("Enter");
        await expect(dock).toContainText(detail);
        await expect(rows.locator(".waiting")).toHaveCount(1);
        const record = readDaemonRecord(profile);
        if (!record?.owned) throw new Error("Expected isolated desktop service");
        const client = new DaemonClient(record);
        const workspace = (await client.workspaces()).find((w) => w.projectless);
        if (!workspace) throw new Error("Expected a projectless workspace");
        await page.locator(".project-select").hover();
        await page.getByRole("button", { name: "New task in Atlas" }).click();
        await expect(page.locator(".project-row.is-current")).toContainText("Atlas");
        await expect(dock).toHaveCount(0);
        await expect(rows.locator(".waiting")).toHaveCount(1);
        await prompt.fill("Keep this draft");
        const toggle = page.locator(".standalone-toggle");
        await toggle.click();
        await expect(toggle).toHaveAccessibleName("Separate chats, Awaiting a decision");

        // A second client starts work after navigation, without any timing assumptions.
        const sessionId = "s_parked";
        const run = { type: "run", prompt: "Second request", sessionId };
        expect(await client.send(workspace.id, run)).toMatchObject({ ok: true });
        await expect(page.locator(".toast-text")).toContainText([`Separate chats: ${notice}`]);
        await expect(page.locator("body")).not.toContainText(detail);
        await expect(dock).toHaveCount(0);
        await toggle.click();
        await expect(rows.locator(".waiting")).toHaveCount(2);
        await expect(rows.locator(".waiting").first()).toBeInViewport();
        await expect(rows.locator(".waiting").last()).toBeInViewport();
        for (const [width, height] of [
          [1480, 940],
          [1180, 640],
        ] as const) {
          await page.setViewportSize({ width, height });
          await hiddenScreenshot(h, test.info().outputPath(`sidebar-waiting-${width}.png`));
        }
        const stop = { type: "stop", mode: "force", sessionId };
        expect(await client.send(workspace.id, stop)).toMatchObject({ ok: true });
        await expect(rows.locator(".waiting")).toHaveCount(1);
        await expect(prompt).toHaveText("Keep this draft");
        await rows.filter({ has: page.locator(".waiting") }).click();
        await expect(dock).toContainText(detail);
        await dock
          .getByRole("button", { name: ask ? "Dismiss question" : "Deny", exact: true })
          .click();
        await expect(dock).toHaveCount(0);
        await expect(rows.locator(".waiting")).toHaveCount(0);
        expect(h.consoleErrors).toEqual([]);
      } finally {
        await h.close();
      }
    } finally {
      await rm(root, { recursive: true, force: true });
    }
  });
}
