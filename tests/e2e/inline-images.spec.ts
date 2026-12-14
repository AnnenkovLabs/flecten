import { readFile } from "node:fs/promises";
import { join } from "node:path";
import { expect, test } from "@playwright/test";
import { type AppHarness, environmentProblem, launchApp } from "./fixtures";
import { hiddenScreenshot } from "./hidden-screenshot";

const PNG =
  "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=";
const RED =
  "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGP4z8DwHwAFAAH/iZk9HQAAAABJRU5ErkJggg==";

async function paste(h: AppHarness, bytes: string, label: string) {
  await h.app.evaluate(async ({ clipboard, ClipboardItem }, png) => {
    await clipboard.write([
      new ClipboardItem({
        "image/png": new Blob([Buffer.from(png, "base64")], { type: "image/png" }),
      }),
    ]);
  }, bytes);
  const prompt = h.page.locator("#prompt");
  await prompt.press("ControlOrMeta+v");
  const chip = prompt.locator('[data-kind="image"]').filter({ hasText: label });
  await expect(chip).toBeVisible();
  const path = await chip.getAttribute("data-path");
  if (!path) throw new Error("The image chip is missing its source");
  return `data:image/png;base64,${await readFile(path, "base64")}`;
}

async function received(h: AppHarness, marker = "Left side") {
  const config = JSON.parse(await readFile(join(h.cwd, "flecten.config.json"), "utf8"));
  const url = new URL("/control/requests", config.providers.e2e.baseUrl);
  const requests = (await (await fetch(url)).json()) as { role: string; content: unknown }[][];
  return requests
    .flat()
    .find((message) => message.role === "user" && JSON.stringify(message.content).includes(marker))
    ?.content;
}

test("editing keeps the saved image label when a new screenshot is pasted before it", async () => {
  const problem = environmentProblem();
  test.skip(Boolean(problem), problem);
  const h = await launchApp({
    locale: "en",
    recordRequests: true,
    firstCalls: [],
    reply: "Checked.",
    models: { "e2e-model": { name: "Vision", context: 131072, output: 4096, vision: true } },
  });
  try {
    await h.page.emulateMedia({ reducedMotion: "reduce" });
    const prompt = h.page.locator("#prompt");
    await prompt.fill("Compare ");
    await prompt.press("End");
    const first = await paste(h, PNG, "Image 1");
    await h.page.getByRole("button", { name: "Send", exact: true }).click();
    const edit = h.page.getByRole("button", { name: "Edit message", exact: true });
    await expect(edit).toBeEnabled();
    await edit.click();
    const saved = h.page.getByRole("list", { name: "Attachments", exact: true });
    await expect(saved).toContainText("Image 1");
    await prompt.press("Home");
    await h.page.keyboard.type("Now ");
    const second = await paste(h, RED, "Image 2");
    expect(second).not.toEqual(first);
    for (const size of [
      { width: 1480, height: 940 },
      { width: 1180, height: 640 },
    ]) {
      await h.page.setViewportSize(size);
      await hiddenScreenshot(h, test.info().outputPath(`edit-inline-${size.width}.png`));
    }
    await h.page.getByRole("button", { name: "Save & send", exact: true }).click();
    await expect
      .poll(() => received(h, "Now "))
      .toMatchObject([
        { type: "text", text: "Now Image 2:" },
        { type: "image_url", image_url: { url: second } },
        { type: "text", text: " Compare Image 1:" },
        { type: "image_url", image_url: { url: first } },
        { type: "text" },
      ]);
    await expect(edit).toBeEnabled();
    await edit.click();
    await expect(saved.getByRole("listitem")).toHaveCount(2);
    await expect(saved).toContainText("Image 1");
    await expect(saved).toContainText("Image 2");
    await saved.getByRole("listitem").filter({ hasText: "Image 1" }).getByRole("button").click();
    await expect(saved).not.toContainText("Image 1");
    await paste(h, PNG, "Image 1");
    await expect(saved).toContainText("Image 2");
    expect(h.consoleErrors).toEqual([]);
  } finally {
    await h.close();
  }
});

for (const vision of [true, false]) {
  test(`pasted chips reach the model in document order as ${vision ? "images" : "descriptions"}`, async () => {
    const problem = environmentProblem();
    test.skip(Boolean(problem), problem);
    const h = await launchApp({
      locale: "en",
      recordRequests: true,
      firstCalls: [],
      reply: "Checked both.",
      models: {
        "e2e-model": { name: "Working model", context: 131072, output: 4096, vision },
        eyes: {
          name: "Vision helper",
          vision: true,
          tools: false,
          cost: { input: 0.1, output: 0.2 },
        },
      },
    });
    try {
      const prompt = h.page.locator("#prompt");
      await prompt.fill("Left side middle ");
      await prompt.press("End");
      const first = await paste(h, PNG, "Image 1");
      await prompt.press("End");
      await h.page.keyboard.type("right side");
      // Put the caret between the two words, not at the end of the first paste.
      const caret = await prompt.evaluate((element) => {
        const text = element.querySelector("p")?.firstChild;
        if (!text) throw new Error("Missing prompt text");
        const range = document.createRange();
        range.setStart(text, "Left side ".length);
        range.collapse(true);
        const box = range.getBoundingClientRect();
        return { x: box.x, y: box.y + box.height / 2 };
      });
      await h.page.mouse.click(caret.x, caret.y);
      const second = await paste(h, RED, "Image 2");
      expect(second).not.toEqual(first);
      await expect(prompt).toHaveText("Left side Image 2 middle Image 1 right side");
      if (vision) {
        for (const size of [
          { width: 1480, height: 940 },
          { width: 1180, height: 640 },
        ]) {
          await h.page.setViewportSize(size);
          await hiddenScreenshot(h, test.info().outputPath(`inline-${size.width}.png`));
        }
      }
      await h.page.getByRole("button", { name: "Send", exact: true }).click();
      await expect.poll(() => received(h)).toBeDefined();
      const content = await received(h);
      if (vision) {
        expect(content).toMatchObject([
          { type: "text", text: "Left side Image 2:" },
          { type: "image_url", image_url: { url: second } },
          { type: "text", text: " middle Image 1:" },
          { type: "image_url", image_url: { url: first } },
          { type: "text", text: expect.stringContaining(" right side") },
        ]);
      } else {
        expect(typeof content).toBe("string");
        const sections = String(content).split("A screenshot with a small test image.");
        expect(sections).toHaveLength(3);
        expect(sections[0]).toContain("Left side Image 2:");
        expect(sections[1]).toContain("middle Image 1:");
        expect(sections[2]).toContain("right side");
      }
      expect(JSON.stringify(content)).not.toContain("flecten-images-");
      expect(h.consoleErrors).toEqual([]);
    } finally {
      await h.close();
    }
  });
}
