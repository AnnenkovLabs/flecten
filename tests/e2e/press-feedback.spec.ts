import { expect, type Locator, test } from "@playwright/test";
import { launchApp } from "./fixtures";

function tone(button: Locator, layer = "::before") {
  return button.evaluate((node, pseudo) => {
    const paint = getComputedStyle(node, pseudo);
    return {
      opacity: Number(paint.opacity),
      duration: Number.parseFloat(paint.transitionDuration),
    };
  }, layer);
}

test("pressing a control changes its tone without shifting its label, hit area or anchor", async () => {
  const h = await launchApp({ locale: "en" });
  const { page } = h;
  try {
    await page.emulateMedia({ reducedMotion: "no-preference" });
    const trigger = page.locator(".ns-picker-trigger");
    const label = trigger.locator(".ns-picker-name");
    await trigger.hover();
    const anchorBox = await trigger.boundingBox();
    const textBox = await label.boundingBox();
    const idle = await tone(trigger);
    expect(idle.opacity).toBe(0);
    await page.mouse.down();
    await expect.poll(async () => (await tone(trigger)).opacity).toBeGreaterThan(0);
    const down = await tone(trigger);
    expect(down.duration).toBeGreaterThan(0);
    expect(down.duration).toBeLessThan(idle.duration);
    expect(await trigger.boundingBox()).toEqual(anchorBox);
    expect(await label.boundingBox()).toEqual(textBox);
    await page.mouse.up();
    await expect(trigger).toHaveAttribute("aria-expanded", "true");
    await expect.poll(async () => (await tone(trigger)).opacity).toBe(0);
    await page.keyboard.press("Escape");
    await expect(trigger).toBeFocused();

    await page.emulateMedia({ reducedMotion: "reduce" });
    await page.keyboard.down("Space");
    const keyboard = await tone(trigger);
    expect(keyboard.opacity).toBeGreaterThan(0);
    expect(keyboard.duration).toBe(0);
    expect(await trigger.boundingBox()).toEqual(anchorBox);
    await page.keyboard.up("Space");
    await expect(trigger).toHaveAttribute("aria-expanded", "true");
    expect((await tone(trigger)).opacity).toBe(0);
    await page.keyboard.press("Escape");

    const send = page.locator(".composer-primary.send");
    await expect(send).toBeDisabled();
    await send.hover();
    await page.mouse.down();
    expect((await tone(send, "::after")).opacity).toBe(0);
    await page.mouse.up();
    await page.locator("#prompt").fill("Not sent");
    await expect(send).toBeEnabled();
    await send.hover();
    const sendBox = await send.boundingBox();
    await page.mouse.down();
    expect((await tone(send, "::after")).opacity).toBeGreaterThan(0);
    expect(await send.boundingBox()).toEqual(sendBox);
    await page.mouse.move(1, 1);
    await page.mouse.up();
    expect((await tone(send, "::after")).opacity).toBe(0);
    await expect(page.locator("#prompt")).toHaveText("Not sent");
    expect(h.consoleErrors).toEqual([]);
  } finally {
    await h.close();
  }
});
