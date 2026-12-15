import { expect, test } from "@playwright/test";
import { launchApp } from "./fixtures";

test("overlays leave visually without holding focus or swallowing a quick reopen", async () => {
  const app = await launchApp({ locale: "en" });
  try {
    const { page } = app;
    await page.emulateMedia({ reducedMotion: "no-preference" });
    const settings = page.getByRole("button", { name: "Settings", exact: true });
    const dialog = page.locator("dialog.settings-dialog");
    const trigger = dialog.getByRole("combobox", { name: "Send message", exact: true });
    const menu = page.locator(".floating-menu:popover-open");
    const log = await page.evaluateHandle(() => {
      const events: string[] = [];
      document.addEventListener(
        "transitionrun",
        (event) => {
          const node = event.target;
          if (!(node instanceof HTMLElement) || event.propertyName !== "opacity") return;
          if (!node.matches(".floating-menu, .settings-dialog, .ns-picker-menu")) return;
          const kind = node.matches("dialog")
            ? "dialog"
            : node.hasAttribute("popover")
              ? "menu"
              : "picker";
          const phase = node.inert ? "out" : "in";
          events.push(`${kind}${event.pseudoElement}:${phase}`);
        },
        true,
      );
      return events;
    });

    const picker = page.locator(".ns-picker-trigger");
    await picker.click();
    await expect(page.locator(".ns-picker-menu")).toHaveCSS("opacity", "1");
    await page.keyboard.press("Escape");
    await expect(page.locator(".ns-picker-menu")).toBeHidden();
    await expect(picker).toBeFocused();

    await settings.click();
    await expect(dialog).toHaveCSS("opacity", "1");
    await trigger.press("Enter");
    await expect(menu).toHaveCSS("opacity", "1");
    await expect(menu).toHaveCSS("scale", "none");
    await expect(menu.getByRole("option", { selected: true })).toBeFocused();

    // Reopen from inside the actual exit, independently of machine/frame speed.
    await trigger.evaluate((opener) => {
      document
        .querySelector(".floating-menu:popover-open")
        ?.addEventListener("transitionrun", function reopen(event) {
          if (!(event instanceof TransitionEvent) || event.propertyName !== "opacity") return;
          if (
            event.target !== event.currentTarget ||
            !(event.target instanceof HTMLElement) ||
            !event.target.inert
          )
            return;
          event.target.removeEventListener("transitionrun", reopen);
          (opener as HTMLButtonElement).click();
        });
    });
    await page.keyboard.press("Escape");
    await expect.poll(() => log.jsonValue()).toContain("menu:out");
    await expect(menu).toHaveCSS("opacity", "1");
    await expect(menu.getByRole("option", { selected: true })).toBeFocused();
    await page.keyboard.press("Escape");
    await expect(trigger).toBeFocused();
    await expect(page.locator(".floating-menu")).toHaveCount(0);
    await page.keyboard.press("Escape");
    await expect(settings).toBeFocused();
    await expect(dialog).toHaveCount(0);
    expect(await log.jsonValue()).toEqual(
      expect.arrayContaining(["picker:in", "picker:out", "dialog:in", "dialog:out", "menu:in"]),
    );

    await page.emulateMedia({ reducedMotion: "reduce" });
    await settings.click();
    await expect(dialog).toHaveCSS("transition-duration", "0s");
    await trigger.press("Enter");
    await expect(menu).toHaveCSS("transition-duration", "0s");
    await expect(menu).toHaveCSS("translate", "none");
    await page.keyboard.press("Escape");
    await expect(trigger).toBeFocused();
    await expect(page.locator(".floating-menu")).toHaveCount(0);
    await page.keyboard.press("Escape");
    await expect(settings).toBeFocused();
    await expect(dialog).toHaveCount(0);
    expect(app.consoleErrors).toEqual([]);
  } finally {
    await app.close();
  }
});
