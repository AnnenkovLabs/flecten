import { mkdir, mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { expect, test } from "@playwright/test";
import { readDaemonRecord } from "../../shared/daemon-protocol.cjs";
import { setProjectTrust } from "../../shared/project-index.cjs";
import { DaemonClient } from "../../src/daemon/client";
import { launchApp } from "./fixtures";
import { hiddenScreenshot } from "./hidden-screenshot";

test("switching between a project and Separate chats keeps both runs and sidebar rows alive", async () => {
  const root = await mkdtemp(join(tmpdir(), "flecten-sidebar-"));
  const profile = join(root, "profile");
  const standalone = join(profile, "projectless");
  const atlas = join(root, "Atlas");
  try {
    for (const folder of [atlas, standalone]) {
      await mkdir(folder, { recursive: true });
      await writeFile(join(folder, "README.md"), "Sidebar test");
    }
    setProjectTrust(profile, atlas, "trusted");
    const h = await launchApp({
      locale: "en",
      projectless: true,
      appProfile: true,
      userData: profile,
      holdSummary: true,
    });
    try {
      const { page } = h;
      const prompt = page.locator("#prompt");
      const pending = page.getByRole("status", { name: "Preparing summary" });
      const chat = page.locator(".standalone-tasks .task-row");
      const project = page.locator(".project-group .task-row");
      const sidebar = page.locator(".side-projects");
      const start = async (title: string) => {
        await prompt.fill(title);
        await prompt.press("Enter");
        await expect(pending).toBeVisible();
      };
      await expect(page.locator(".composer-bar")).toContainText("E2E Mock");
      await start("Independent request");
      const daemon = readDaemonRecord(profile);
      if (!daemon?.owned) throw new Error("Expected isolated desktop service");
      const client = new DaemonClient(daemon);
      const worker = async () => (await client.workspaces()).find((w) => w.projectless)?.pid;
      const original = await worker();
      expect(original).toBeTruthy();
      await page.getByRole("button", { name: "New task", exact: true }).click();
      await expect(pending).toHaveCount(0);
      await chat.click();
      await expect(page.getByRole("button", { name: "Stop", exact: true })).toBeEnabled();
      const originalRow = await chat.elementHandle();
      await sidebar.locator(".project-select").hover();
      await sidebar.getByRole("button", { name: "New task in Atlas" }).click();
      await expect(sidebar.locator(".project-row.is-current")).toContainText("Atlas");
      await expect(pending).toHaveCount(0);
      await start("Atlas request");
      await expect(project.locator(".working")).toBeVisible();
      expect.soft(await originalRow?.evaluate((el) => el.isConnected)).toBe(true);
      expect(await worker()).toBe(original);
      await expect(chat.locator(".working")).toBeVisible();
      const atlasRow = await project.elementHandle();
      await chat.click();
      await expect(chat).toHaveAttribute("aria-current", "page");
      await expect(page.getByRole("button", { name: "Stop", exact: true })).toBeEnabled();
      await expect(page.locator(".thread")).toContainText("Independent request");
      expect(await atlasRow?.evaluate((el) => el.isConnected)).toBe(true);
      await expect(project.locator(".working")).toBeVisible();
      for (const [width, height] of [
        [1480, 940],
        [1180, 640],
      ] as const) {
        await page.setViewportSize({ width, height });
        await hiddenScreenshot(h, test.info().outputPath(`sidebar-running-${width}.png`));
      }
      await h.releaseSummary();
      await expect(page.locator("iframe.summary")).toBeVisible();
      await expect(chat.locator(".done")).toBeVisible();
      await expect(project.locator(".done")).toBeVisible();
      await expect
        .poll(async () => (await client.workspaces()).find((w) => !w.projectless)?.state)
        .toBe("stopped");
      await project.click();
      await expect(project).toHaveAttribute("aria-current", "page");
      await expect(page.locator(".thread")).toContainText("Atlas request");
      await expect(page.locator("iframe.summary")).toBeVisible();
      await expect(page.locator(".msg.user")).toHaveCount(1);
      await expect(page.locator(".thread")).not.toContainText("Independent request");
      expect(h.consoleErrors).toEqual([]);
    } finally {
      await h.close();
    }
  } finally {
    await rm(root, { recursive: true, force: true });
  }
});
