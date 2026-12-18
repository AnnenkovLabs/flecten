import { mkdir, rm, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { expect, type Locator, test } from "@playwright/test";
import { PROMPT_CLIPBOARD_TYPE } from "../../ui/src/lib/composer/prompt-clipboard";
import { environmentProblem, launchApp } from "./fixtures";
import { hiddenScreenshot } from "./hidden-screenshot";

/** Minimal valid colorful PNG generator (uncompressed zlib stored blocks) so screenshots look vivid. */
function makeSolidPng(width: number, height: number, r: number, g: number, b: number): Buffer {
  const crcTable = new Uint32Array(256);
  for (let n = 0; n < 256; n++) {
    let c = n;
    for (let k = 0; k < 8; k++) c = (c & 1) !== 0 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
    crcTable[n] = c >>> 0;
  }
  const crc32 = (buf: Buffer): number => {
    let c = 0xffffffff;
    for (const byte of buf) c = (crcTable[(c ^ byte) & 0xff] ?? 0) ^ (c >>> 8);
    return (c ^ 0xffffffff) >>> 0;
  };
  const chunk = (type: string, data: Buffer): Buffer => {
    const typeBuf = Buffer.from(type, "ascii");
    const len = Buffer.alloc(4);
    len.writeUInt32BE(data.length, 0);
    const crcBuf = Buffer.alloc(4);
    crcBuf.writeUInt32BE(crc32(Buffer.concat([typeBuf, data])), 0);
    return Buffer.concat([len, typeBuf, data, crcBuf]);
  };
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(width, 0);
  ihdr.writeUInt32BE(height, 4);
  ihdr[8] = 8;
  ihdr[9] = 2;
  const raw = Buffer.alloc(height * (1 + width * 3));
  for (let y = 0; y < height; y++) {
    const row = y * (1 + width * 3);
    raw[row] = 0;
    for (let x = 0; x < width; x++) {
      const px = row + 1 + x * 3;
      const grid = ((x >> 4) + (y >> 4)) % 2 === 0;
      raw[px] = grid ? r : Math.min(255, r + 48);
      raw[px + 1] = grid ? g : Math.min(255, g + 36);
      raw[px + 2] = grid ? b : Math.min(255, b + 56);
    }
  }
  const blocks: Buffer[] = [Buffer.from([0x78, 0x01])];
  for (let offset = 0; offset < raw.length; offset += 65535) {
    const slice = raw.subarray(offset, Math.min(raw.length, offset + 65535));
    const final = offset + slice.length >= raw.length ? 1 : 0;
    const hdr = Buffer.alloc(5);
    hdr[0] = final;
    hdr.writeUInt16LE(slice.length, 1);
    hdr.writeUInt16LE(~slice.length & 0xffff, 3);
    blocks.push(hdr, slice);
  }
  let s1 = 1;
  let s2 = 0;
  for (const byte of raw) {
    s1 = (s1 + byte) % 65521;
    s2 = (s2 + s1) % 65521;
  }
  const adler = Buffer.alloc(4);
  adler.writeUInt32BE(((s2 << 16) | s1) >>> 0, 0);
  blocks.push(adler);
  return Buffer.concat([
    Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]),
    chunk("IHDR", ihdr),
    chunk("IDAT", Buffer.concat(blocks)),
    chunk("IEND", Buffer.alloc(0)),
  ]);
}

async function pasteImageTags(prompt: Locator, entries: Array<{ path: string; label: string }>) {
  await prompt.evaluate(
    (element, { entries, mime }) => {
      let text = "";
      const mentions = entries.map((entry, index) => {
        if (index > 0) text += " and ";
        const start = text.length;
        text += `@${entry.path}`;
        return { start, end: text.length, path: entry.path, kind: "image", label: entry.label };
      });
      const data = new DataTransfer();
      data.setData("text/plain", text);
      data.setData(mime, JSON.stringify({ text, mentions }));
      element.dispatchEvent(
        new ClipboardEvent("paste", { clipboardData: data, bubbles: true, cancelable: true }),
      );
    },
    { entries, mime: PROMPT_CLIPBOARD_TYPE },
  );
}

test("sent message keeps photo tags and opens view-only Discord-style loupe lightbox", async () => {
  const problem = environmentProblem();
  test.skip(Boolean(problem), problem);
  const h = await launchApp({
    locale: "en",
    firstCalls: [],
    reply: "Both screenshots look clear.",
  });
  const shotDir = process.env.FLECTEN_VERIFY_SHOTS;
  if (shotDir) await mkdir(shotDir, { recursive: true });
  const saveShot = async (name: string) => {
    const target = shotDir ? join(shotDir, name) : test.info().outputPath(name);
    await hiddenScreenshot(h, target);
  };

  try {
    const { page } = h;
    const firstPath = join(h.cwd, "shot-alpha.png");
    const secondPath = join(h.cwd, "shot-beta.png");
    await writeFile(firstPath, makeSolidPng(320, 200, 92, 68, 168));
    await writeFile(secondPath, makeSolidPng(240, 280, 44, 138, 128));

    const prompt = page.locator("#prompt");
    const send = page.getByRole("button", { name: "Send", exact: true });
    await prompt.fill("Compare ");
    await prompt.press("End");
    await pasteImageTags(prompt, [
      { path: firstPath, label: "Image 1" },
      { path: secondPath, label: "Image 2" },
    ]);
    await send.click();

    await expect(page.locator(".thread").first()).toContainText("Both screenshots look clear.");
    const bubble = page.locator(".msg.user .bubble").first();
    const tags = bubble.locator(".msg-image-chip");
    await expect(tags).toHaveCount(2);
    await expect(tags.nth(0)).toContainText("Image 1");
    await expect(tags.nth(1)).toContainText("Image 2");
    expect(await bubble.textContent()).not.toContain("shot-alpha.png");
    expect(await bubble.textContent()).not.toContain("shot-beta.png");

    await page.setViewportSize({ width: 1480, height: 940 });
    await saveShot("thread-tags-1480.png");

    // Click photo tag -> opens view-only lightbox (no Edit button)
    await tags.nth(0).click();
    const dialog = page.locator("dialog.iv-modal[open]");
    await expect(dialog).toBeVisible();
    await expect(dialog.locator(".iv-title")).toHaveText("Image 1");
    await expect(dialog.locator(".iv-counter")).toHaveText("1 / 2");
    await expect(dialog.getByRole("button", { name: "Edit", exact: true })).toHaveCount(0);
    await expect(dialog.locator("img.iv-image")).toBeVisible();

    // Activate Discord-style Loupe via L key and move mouse over the image center
    await page.keyboard.press("KeyL");
    const imgBox = await dialog.locator(".iv-image-frame").boundingBox();
    expect(imgBox).not.toBeNull();
    if (imgBox) {
      await page.mouse.move(imgBox.x + imgBox.width / 2, imgBox.y + imgBox.height / 2);
    }
    await expect(dialog.locator(".iv-loupe")).toBeVisible();
    await expect(dialog.locator(".iv-loupe-badge")).toContainText("×");
    await saveShot("viewer-loupe-1480.png");

    // Verify 1180x640 compact viewport as well
    await page.setViewportSize({ width: 1180, height: 640 });
    const imgBoxSmall = await dialog.locator(".iv-image-frame").boundingBox();
    if (imgBoxSmall) {
      await page.mouse.move(
        imgBoxSmall.x + imgBoxSmall.width / 2,
        imgBoxSmall.y + imgBoxSmall.height / 2,
      );
    }
    await saveShot("viewer-loupe-1180.png");

    // Unlock loupe, zoom in, and verify LMB drag pans the photo cleanly across the canvas.
    await page.keyboard.press("KeyL");
    await dialog.getByRole("button", { name: "Zoom in" }).click();
    await dialog.getByRole("button", { name: "Zoom in" }).click();
    const frame = dialog.locator(".iv-image-frame");
    const beforePan = await frame.boundingBox();
    expect(beforePan).not.toBeNull();
    if (beforePan) {
      const startX = beforePan.x + beforePan.width / 2;
      const startY = beforePan.y + beforePan.height / 2;
      await page.mouse.move(startX, startY);
      await page.mouse.down();
      await page.mouse.move(startX + 120, startY - 60, { steps: 6 });
      await page.mouse.up();
      const afterPan = await frame.boundingBox();
      expect(afterPan).not.toBeNull();
      if (afterPan) {
        const afterCenterX = afterPan.x + afterPan.width / 2;
        const afterCenterY = afterPan.y + afterPan.height / 2;
        expect(afterCenterX - startX).toBeCloseTo(120, 0);
        expect(afterCenterY - startY).toBeCloseTo(-60, 0);
      }
    }

    // Switch to Image 2 via gallery arrow, then close
    await dialog.getByRole("button", { name: "Next image" }).click();
    await expect(dialog.locator(".iv-title")).toHaveText("Image 2");
    await expect(dialog.locator(".iv-counter")).toHaveText("2 / 2");
    await page.keyboard.press("Escape"); // closes modal
    await expect(dialog).toHaveCount(0);

    // Delete original source files and reload: durable session media must still render and load cleanly.
    await rm(firstPath, { force: true });
    await rm(secondPath, { force: true });
    await page.reload();
    const reloadedTags = page.locator(".msg.user .bubble .msg-image-chip");
    await expect(reloadedTags).toHaveCount(2);
    expect(await page.locator(".msg.user .bubble").first().textContent()).not.toContain(
      "shot-alpha.png",
    );
    await reloadedTags.nth(1).click();
    await expect(dialog).toBeVisible();
    await expect(dialog.locator("img.iv-image")).toBeVisible();
    await saveShot("viewer-reloaded-1180.png");
    expect(h.consoleErrors).toEqual([]);
  } finally {
    await h.close();
  }
});
