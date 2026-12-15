import { readFile } from "node:fs/promises";
import { join } from "node:path";
import { expect, type Locator, test } from "@playwright/test";
import { MAX_INLINE_IMAGES } from "../../shared/inline-images";
import { PROMPT_CLIPBOARD_TYPE } from "../../ui/src/lib/composer/prompt-clipboard";
import { environmentProblem, launchApp } from "./fixtures";
import { hiddenScreenshot } from "./hidden-screenshot";

async function pasteImages(prompt: Locator, offset: number, count: number) {
  await prompt.evaluate(
    (element, { offset, count, mime }) => {
      let text = "";
      const mentions = Array.from({ length: count }, (_, index) => {
        const id = offset + index + 1;
        const path = `picture-${id}.png`;
        const start = text.length;
        text += `@${path} `;
        return { start, end: text.length - 1, path, kind: "image", label: `Image ${id}` };
      });
      const data = new DataTransfer();
      data.setData("text/plain", text);
      data.setData(mime, JSON.stringify({ text, mentions }));
      element.dispatchEvent(
        new ClipboardEvent("paste", { clipboardData: data, bubbles: true, cancelable: true }),
      );
    },
    { offset, count, mime: PROMPT_CLIPBOARD_TYPE },
  );
}

test("an oversized image draft survives Send and an IPC refusal leaves the composer usable", async () => {
  const problem = environmentProblem();
  test.skip(Boolean(problem), problem);
  const reply = "Retried successfully.";
  const h = await launchApp({ locale: "en", recordRequests: true, firstCalls: [], reply });
  try {
    const { page, app } = h;
    const prompt = page.locator("#prompt");
    const send = page.getByRole("button", { name: "Send", exact: true });
    const config = JSON.parse(await readFile(join(h.cwd, "flecten.config.json"), "utf8"));
    const requests = new URL("/control/requests", config.providers.e2e.baseUrl);
    await prompt.fill("Keep this draft ");
    await prompt.press("End");
    await pasteImages(prompt, 0, MAX_INLINE_IMAGES);
    await pasteImages(prompt, MAX_INLINE_IMAGES, 1);
    const chips = prompt.locator('[data-kind="image"]');
    await expect(chips).toHaveCount(MAX_INLINE_IMAGES + 1);
    const original = await prompt.textContent();
    await send.click();
    await expect(
      page.getByText(
        `Too many image references. Keep at most ${MAX_INLINE_IMAGES} in this message.`,
      ),
    ).toBeVisible();
    await expect(chips).toHaveCount(MAX_INLINE_IMAGES + 1);
    expect(await prompt.textContent()).toBe(original);
    await expect(send).toBeEnabled();
    for (const size of [
      { width: 1480, height: 940 },
      { width: 1180, height: 640 },
    ]) {
      await page.setViewportSize(size);
      await hiddenScreenshot(h, test.info().outputPath(`image-limit-${size.width}.png`));
    }
    await page.reload();
    await expect(chips).toHaveCount(MAX_INLINE_IMAGES + 1);
    expect(await prompt.textContent()).toBe(original);

    // Simulate an older client whose invalid metadata bypasses composer validation.
    // Leave the real command id and sidecar response path intact.
    await app.evaluate(({ ipcMain }, count) => {
      function inject(_event: unknown, command: { type: string; inlineImages?: unknown[] }) {
        if (command.type !== "run") return;
        ipcMain.off("agent:command", inject);
        command.inlineImages = Array.from({ length: count }, () => ({ start: 0, path: "a.png" }));
      }
      ipcMain.prependListener("agent:command", inject);
    }, MAX_INLINE_IMAGES + 1);
    await prompt.fill("A stale request");
    await send.click();
    await expect(page.locator('.error-card[data-error-kind="invalid_request"]')).toContainText(
      "Could not send",
    );
    await expect(page.getByRole("button", { name: "Stop", exact: true })).toBeHidden();
    expect(await (await fetch(requests)).json()).toEqual([]);

    await prompt.fill("Try again");
    await send.click();
    await expect(page.locator(".thread").first()).toContainText(reply);
    expect(h.consoleErrors).toEqual([]);
  } finally {
    await h.close();
  }
});
