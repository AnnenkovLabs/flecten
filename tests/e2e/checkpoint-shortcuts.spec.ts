import { existsSync } from "node:fs";
import { readdir, readFile, rename, unlink, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { expect, test } from "@playwright/test";
import { launchApp } from "./fixtures";
import { hiddenScreenshot } from "./hidden-screenshot";

test("only a visible, selected task can undo or redo freshly listed files", async () => {
  const h = await launchApp({
    locale: "en",
    reply: "Notes ready.",
    firstCalls: [{ name: "write", arguments: { path: "notes.txt", content: "fixture notes" } }],
  });
  const { page, cwd } = h;
  const note = join(cwd, "notes.txt");
  const manifests = join(cwd, ".flecten", "checkpoints", "manifests");
  const prompt = page.locator("#prompt");
  const thread = page.locator("#tab-thread");
  const newTask = page.getByRole("button", { name: "New task", exact: true });
  const ready = page.locator("#tab-history .tab-count");
  const write = async (title: string) => {
    await prompt.fill(title);
    await prompt.press("Enter");
    await expect(page.locator(".thread")).toContainText("Notes ready.");
    await expect(ready).toBeVisible();
    expect(await readFile(note, "utf8")).toBe("fixture notes");
  };
  try {
    await page.emulateMedia({ reducedMotion: "reduce" });
    await write("Write first notes");
    const [first] = await readdir(manifests);
    if (!first) throw new Error("Missing snapshot");
    const original = JSON.parse(await readFile(join(manifests, first), "utf8"));

    await page.locator("#tab-history").click();
    const rollback = page.getByRole("button", { name: "Roll back", exact: true });
    await expect(rollback).toBeEnabled();
    await rollback.press("ControlOrMeta+z");
    // Fail the real sidecar's directory read in this disposable project only.
    await rename(manifests, `${manifests}.saved`);
    await writeFile(manifests, "Not a directory");
    await thread.click();
    await thread.press("ControlOrMeta+z");
    await expect(page.locator(".toast.is-error")).toContainText("Could not load snapshots");
    await page.locator("#tab-history").click();
    await page.getByRole("button", { name: "Refresh history" }).click();
    await expect(page.locator(".history-status.is-error")).toBeVisible();
    await expect(rollback).toBeDisabled();
    for (const size of [
      { width: 1480, height: 940 },
      { width: 1180, height: 640 },
    ]) {
      await page.setViewportSize(size);
      await expect(rollback).toBeInViewport();
      await hiddenScreenshot(h, test.info().outputPath(`history-error-${size.width}.png`));
    }
    await thread.click();
    expect(await readFile(note, "utf8")).toBe("fixture notes");
    await unlink(manifests);
    await rename(`${manifests}.saved`, manifests);

    await thread.press("ControlOrMeta+z");
    await expect.poll(() => existsSync(note)).toBe(false);
    await expect(page.locator(".toast").filter({ hasText: "Undone:" })).toBeVisible();
    await thread.press("ControlOrMeta+Shift+z");
    await expect(page.locator(".toast").filter({ hasText: "Restored:" })).toBeVisible();
    expect(await readFile(note, "utf8")).toBe("fixture notes");

    await newTask.click();
    await expect(thread).toHaveCount(0);
    await page.locator(".model-button").press("ControlOrMeta+z");
    await page.locator(".task-row").filter({ hasText: "Write first notes" }).click();
    await expect(page.locator(".thread")).toContainText("Write first notes");
    await expect(ready).toHaveText("1");
    expect(await readFile(note, "utf8")).toBe("fixture notes");
    await page.getByRole("button", { name: "IDE", exact: true }).click();
    await expect(page.locator("#ide-agent")).toBeVisible();
    await prompt.fill("/undo");
    await expect(page.locator(".lh-slash-menu")).toBeVisible();
    await prompt.press("Enter");
    await expect.poll(() => existsSync(note)).toBe(false);
    await page.locator(".mode-switch").getByRole("button", { name: "Agent", exact: true }).click();

    await newTask.click();
    await write("Write second notes");
    await expect(ready).toHaveText("2");
    await thread.press("ControlOrMeta+z");
    await expect.poll(() => existsSync(note)).toBe(false);
    const second = (await readdir(manifests)).find((name) => name !== first);
    if (!second) throw new Error("Missing second snapshot");
    const other = JSON.parse(await readFile(join(manifests, second), "utf8"));
    expect(other.sessionId).not.toBe(original.sessionId);
    await page.locator(".task-row").filter({ hasText: "Write first notes" }).click();
    await expect(page.locator(".thread")).toContainText("Write first notes");
    await expect(ready).toHaveText("2");
    // Each chat remembers its own undone step, whatever another one undid since.
    await thread.press("ControlOrMeta+Shift+z");
    await expect.poll(() => existsSync(note)).toBe(true);
    await expect(page.locator(".toast").filter({ hasText: "Restored:" })).toBeVisible();
    await thread.press("ControlOrMeta+Shift+z");
    await expect(page.locator(".toast").filter({ hasText: "Nothing to retry" })).toBeVisible();
    await unlink(note);

    // A stale client cannot force an unrelated restore through the real command handler.
    const rejected = await page.evaluate(
      ({ id, sessionId }) =>
        new Promise<boolean>((resolve, reject) => {
          const agent = window.desktop?.agent;
          if (!agent) return reject(new Error("No agent"));
          const requestId = crypto.randomUUID();
          const off = agent.onEvent((event) => {
            if (event.type !== "response" || event.requestId !== requestId) return;
            clearTimeout(timer);
            off();
            resolve(!event.ok && Boolean(event.error?.includes("this task")));
          });
          const timer = setTimeout(() => {
            off();
            reject(new Error("Restore timed out"));
          }, 10000);
          agent.send({
            type: "checkpoint.restore",
            id,
            sessionId,
            target: "after",
            currentTaskOnly: true,
            force: true,
            requestId,
          });
        }),
      { id: other.id, sessionId: original.sessionId },
    );
    expect(rejected).toBe(true);
    expect(existsSync(note)).toBe(false);
    expect(h.consoleErrors).toEqual([]);
  } finally {
    await h.close();
  }
});

test("the end of a run leaves the focus where the person put it", async () => {
  const h = await launchApp({ locale: "en", reply: "Notes ready.", delayMs: 1500 });
  const { page } = h;
  try {
    await page.getByRole("button", { name: "New task", exact: true }).click();
    await page.locator("#prompt").fill("Write notes");
    await page.locator("#prompt").press("Enter");
    const stop = page.getByRole("button", { name: "Stop", exact: true });
    await expect(stop).toBeVisible();
    await page.locator("#tab-thread").click();
    await expect(stop).toBeHidden({ timeout: 45_000 });
    // The composer asks for the focus in the next frames, so the check waits for them.
    await page.waitForTimeout(500);
    await expect(page.locator("#tab-thread")).toBeFocused();
    expect(h.consoleErrors).toEqual([]);
  } finally {
    await h.close();
  }
});
