import { mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { expect, test } from "@playwright/test";
import { environmentProblem, launchApp } from "./fixtures";
import { hiddenScreenshot } from "./hidden-screenshot";

const RED =
  "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGP4z8DwHwAFAAH/iZk9HQAAAABJRU5ErkJggg==";

test("files dropped anywhere in the window show up on the message at once", async () => {
  const problem = environmentProblem();
  test.skip(Boolean(problem), problem);
  const folder = await mkdtemp(join(tmpdir(), "flecten-e2e-drop-"));
  const photo = join(folder, "photo_2026-12-26 (2).png");
  const notes = join(folder, "notes.txt");
  await writeFile(photo, Buffer.from(RED, "base64"));
  await writeFile(notes, "hello\n");
  const h = await launchApp({ locale: "en", firstCalls: [], reply: "Seen." });
  const { page } = h;
  try {
    await page.setViewportSize({ width: 1180, height: 640 });
    const input = await page.context().newCDPSession(page);
    const drag = (type: "dragEnter" | "dragOver" | "drop", files: string[], x: number, y: number) =>
      input.send("Input.dispatchDragEvent", {
        type,
        x,
        y,
        data: { items: [], files, dragOperationsMask: 1 },
      });
    const veil = page.locator(".drop-veil");
    const cards = page.getByRole("list", { name: "Attachments" }).getByRole("listitem");
    const chips = page.locator('#prompt [data-kind="image"]');

    // Far from the text, over the list of tasks.
    await drag("dragEnter", [photo, notes], 60, 500);
    await drag("dragOver", [photo, notes], 60, 500);
    await expect(veil).toBeVisible();
    await expect(veil).toContainText("Drop files to attach");
    await hiddenScreenshot(h, test.info().outputPath("over.png"));
    await drag("drop", [photo, notes], 60, 500);
    await expect(veil).toHaveCount(0);
    await expect(cards).toHaveCount(2);
    await expect(cards.filter({ hasText: "photo_2026" }).locator("img")).toBeVisible();
    await expect(chips).toHaveCount(1);

    // The same photo again adds no copy.
    await drag("dragEnter", [photo], 600, 100);
    await drag("drop", [photo], 600, 100);
    await expect(page.getByText("Already attached")).toBeAttached();
    await expect(cards).toHaveCount(2);

    // Messengers may hand over only the contents.
    await page.evaluate((base64) => {
      const bytes = Uint8Array.from(atob(base64), (char) => char.charCodeAt(0));
      const data = new DataTransfer();
      data.items.add(new File([bytes], "from-chat", { type: "image/png" }));
      const at = { dataTransfer: data, bubbles: true, cancelable: true, clientX: 600, clientY: 90 };
      document.body.dispatchEvent(new DragEvent("drop", at));
    }, RED);
    await expect(cards).toHaveCount(3);
    await expect(cards.filter({ hasText: "from-chat.png" }).locator("img")).toBeVisible();
    await hiddenScreenshot(h, test.info().outputPath("attached.png"));

    await cards.filter({ hasText: "photo_2026" }).getByRole("button", { name: "Remove" }).click();
    await expect(chips).toHaveCount(1);
    await expect(cards).toHaveCount(2);
    expect(h.consoleErrors).toEqual([]);
  } finally {
    await h.close();
    await rm(folder, { recursive: true, force: true });
  }
});
