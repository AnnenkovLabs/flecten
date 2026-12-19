import { readFile } from "node:fs/promises";
import { join } from "node:path";
import { expect, test } from "@playwright/test";
import { readDaemonRecord } from "../../shared/daemon-protocol.cjs";
import { untimedText } from "../helpers/message-time";
import { type AppHarness, environmentProblem, launchApp } from "./fixtures";
import { hiddenScreenshot } from "./hidden-screenshot";

async function identity(h: AppHarness) {
  const profile = await h.app.evaluate(({ app }) => app.getPath("userData"));
  const record = readDaemonRecord(profile);
  if (!record?.owned) return null;
  const res = await fetch(`${record.url}/v1/workspaces`, {
    headers: { authorization: `Bearer ${record.token}` },
    signal: AbortSignal.timeout(2_000),
  }).catch(() => undefined);
  if (!res?.ok) return null;
  const { workspaces } = (await res.json()) as {
    workspaces: { id: string; pid: number; state: string }[];
  };
  const current = workspaces[0];
  if (current?.state !== "running") return null;
  return { host: record.pid, epoch: record.epoch, runtime: current.pid, workspace: current.id };
}

test("replaces the service, keeps this renderer and draft, and resumes an interrupted request once", async () => {
  const problem = environmentProblem();
  test.skip(Boolean(problem), problem);
  const answer = "The replacement finished this request.";
  const draft = "Preserve this exact draft";
  const h = await launchApp({
    locale: "en",
    delayMs: 3_000,
    firstCalls: [],
    reply: answer,
    recordRequests: true,
  });
  try {
    const { page } = h;
    await expect(page.locator(".composer-bar")).toContainText("E2E Mock");
    const before = await identity(h);
    if (!before) throw new Error("No test daemon is running");
    const document = await page.evaluate(() => performance.timeOrigin);
    const prompt = page.locator("#prompt");
    await prompt.fill(draft);
    await page.getByRole("button", { name: "Settings", exact: true }).click();
    const settings = page.locator("dialog.settings-dialog");
    await settings.getByRole("button", { name: "About", exact: true }).click();
    const restart = settings.getByRole("button", { name: "Restart service" });
    await expect(restart).toBeVisible();
    await page.evaluate(async () => {
      const currentAnimations = globalThis.document
        .getAnimations()
        .filter((animation) => animation.effect?.getTiming().iterations !== Infinity);
      await Promise.allSettled(currentAnimations.map((animation) => animation.finished));
    });
    const overlay = page.locator(".service-recovery");
    await page.setViewportSize({ width: 1480, height: 940 });
    await restart.click();
    await expect(overlay).toContainText("Restarting service");
    await page.keyboard.press("Escape");
    // The closed dialog is kept mounted for its outro. Wait for the handoff to the conversation.
    await expect(settings).toHaveCount(0);
    await expect(overlay).toHaveCount(1);
    // Observe the brief confirmation while the hidden window repaints for the screenshot.
    await Promise.all([
      expect(overlay).toContainText("Back online"),
      hiddenScreenshot(h, test.info().outputPath("restart-1480.png")),
    ]);
    await expect
      .poll(() => identity(h))
      .toMatchObject({
        workspace: before.workspace,
        host: expect.any(Number),
      });
    const after = await identity(h);
    if (!after) throw new Error("No replacement service");
    expect(after.host).not.toBe(before.host);
    expect(after.epoch).not.toBe(before.epoch);
    expect(after.runtime).not.toBe(before.runtime);
    await expect(prompt).toHaveText(draft);
    await page.getByRole("button", { name: "Send", exact: true }).click();
    const conf = JSON.parse(await readFile(join(h.cwd, "flecten.config.json"), "utf8"));
    const requests = new URL("/control/requests", conf.providers.e2e.baseUrl);
    await expect.poll(async () => (await (await fetch(requests)).json()).length).toBeGreaterThan(0);
    expect(await page.evaluate(() => window.desktop?.restartHost?.())).toBe("busy");
    // Only the isolated fixture's workspace child is stopped. Electron and the host stay up.
    await page.setViewportSize({ width: 1180, height: 640 });
    process.kill(after.runtime, "SIGKILL");
    await expect(overlay).toContainText("Reconnecting");
    await expect(page.locator(".composer-primary").first()).toBeDisabled();
    await hiddenScreenshot(h, test.info().outputPath("restart-1180.png"));
    await expect(page.locator(".thread").first()).toContainText(answer);
    const restored = await identity(h);
    expect(restored?.runtime).not.toBe(after.runtime);
    expect(restored?.host).toBe(after.host);
    expect(await page.evaluate(() => performance.timeOrigin)).toBe(document);
    await expect(page.locator(".thread").first().getByText(draft, { exact: true })).toHaveCount(1);
    await expect(page.locator(".thread").first().getByText(answer, { exact: true })).toHaveCount(1);
    const second = "Continue after the host itself exits";
    await prompt.fill(second);
    await page.getByRole("button", { name: "Send", exact: true }).click();
    await expect
      .poll(async () => {
        const chats = (await (await fetch(requests)).json()) as {
          role: string;
          content: unknown;
        }[][];
        return chats.some((messages) =>
          messages.some(
            (item) => item.role === "user" && untimedText(String(item.content)) === second,
          ),
        );
      })
      .toBe(true);
    process.kill(after.host, "SIGKILL");
    const thread = page.locator(".thread").first();
    await expect(thread.getByText(answer, { exact: true })).toHaveCount(2);
    await expect(thread.getByText(second, { exact: true })).toHaveCount(1);
    await expect.poll(async () => (await identity(h))?.workspace).toBe(after.workspace);
    expect((await identity(h))?.host).not.toBe(after.host);
    expect(await page.evaluate(() => performance.timeOrigin)).toBe(document);
    expect(h.consoleErrors).toEqual([]);
  } finally {
    await h.close();
  }
});
