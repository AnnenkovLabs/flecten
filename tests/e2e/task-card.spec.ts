import { expect, test } from "@playwright/test";
import { launchApp } from "./fixtures";

test("one card follows the pointer along the chats and swaps its content in place", async () => {
  const h = await launchApp({ locale: "en" });
  try {
    const { page } = h;
    const titles = ["First chat", "Second chat whose long name needs two lines here", "Third chat"];
    const rows = page.locator(".sidebar .task-row");
    for (const [index, title] of titles.entries()) {
      await page.keyboard.press("Control+n");
      const prompt = page.locator("#new-session-prompt, #prompt").first();
      await prompt.fill(title);
      await prompt.press("Enter");
      await expect(rows).toHaveCount(index + 1);
      await expect(page.locator(".sidebar .task-status.done")).toHaveCount(index + 1);
    }
    const card = page.locator(".task-card");
    const row = (index: number) => rows.filter({ hasText: titles[index] as string });
    for (const [width, height] of [
      [1480, 940],
      [1180, 640],
    ] as const) {
      await page.setViewportSize({ width, height });
      await page.locator("#prompt").hover();
      await expect(card).toBeHidden();
      await row(2).hover();
      await expect(card).toBeVisible();
      await expect(card.locator(".title")).toHaveText(titles[2] as string);
      await expect(card).toHaveCSS("opacity", "1");
      await page.screenshot({ path: test.info().outputPath(`card-${width}.png`) });

      // Every frame of the way to another row: still open, moving through the space between.
      const frames = page.evaluate(async () => {
        const element = document.querySelector<HTMLElement>(".task-card");
        const seen: { open: boolean; top: number; height: number; leaving: string }[] = [];
        const end = performance.now() + 900;
        while (element && performance.now() < end) {
          await new Promise(requestAnimationFrame);
          const box = element.getBoundingClientRect();
          seen.push({
            open: element.matches(":popover-open"),
            top: box.top,
            height: box.height,
            leaving: element.querySelector(".content[inert] .title")?.textContent ?? "",
          });
        }
        return seen;
      });
      await row(1).hover();
      const seen = await frames;
      expect(seen.every((frame) => frame.open)).toBe(true);
      const [first, last] = [seen[0], seen.at(-1)];
      if (!first || !last) throw new Error("The card was not sampled");
      for (const key of ["top", "height"] as const) {
        const [low, high] = [first[key], last[key]].sort((a, b) => a - b) as [number, number];
        expect(high - low).toBeGreaterThan(5);
        expect(seen.some((frame) => frame[key] > low + 1 && frame[key] < high - 1)).toBe(true);
        // The leaving text must not stretch the card on the way.
        expect(seen.every((frame) => frame[key] > low - 1 && frame[key] < high + 1)).toBe(true);
      }
      expect(seen.map((frame) => frame.leaving).filter(Boolean)).toContain(titles[2]);
      expect(seen.map((frame) => frame.leaving)).not.toContain(titles[1]);
      await expect(card.locator(".title")).toHaveText(titles[1] as string);
      await expect(row(1)).toHaveAccessibleDescription(/Second chat/);
      await page.screenshot({ path: test.info().outputPath(`card-moved-${width}.png`) });
    }
    await page.keyboard.press("Escape");
    await expect(card).toBeHidden();
    await row(0).hover();
    await expect(card).toBeVisible();
    await row(0).click();
    await expect(card).toBeHidden();
  } finally {
    await h.close();
  }
});
