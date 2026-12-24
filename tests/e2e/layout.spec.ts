import { expect, test } from "@playwright/test";
import { type AppHarness, launchApp } from "./fixtures";

/** Desktop, the smallest window, a tiled window, a narrow tile and a phone. */
const SIZES = [
  [1480, 940],
  [1180, 640],
  [740, 760],
  [620, 760],
  [360, 760],
] as const;

async function resize(h: AppHarness, width: number, height: number) {
  await h.app.evaluate(
    ({ BrowserWindow }, size) => {
      const win = BrowserWindow.getAllWindows()[0];
      win?.setMinimumSize(320, 480);
      win?.setContentSize(size[0] ?? 0, size[1] ?? 0);
    },
    [width, height],
  );
  await h.page.waitForFunction((w) => Math.abs(window.innerWidth - w) <= 2, width);
  // The list of sections changes with the width, one frame after the window does.
  await h.page.evaluate(
    () => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))),
  );
}

/** Lists what looks broken in the open settings page. Runs in the renderer. */
function flaws(): string[] {
  const found: string[] = [];
  const main = document.querySelector(".settings-dialog .main-scroll");
  if (!main) return ["no settings page"];
  const box = (element: Element) => element.getBoundingClientRect();
  const visible = (element: Element) =>
    element.checkVisibility({ opacityProperty: true, visibilityProperty: true }) &&
    box(element).width > 1;
  const report = (kind: string, element: Element) =>
    found.push(
      `${kind}: ${element.getAttribute("class") ?? element.tagName} "${element.textContent?.trim().replace(/\s+/g, " ").slice(0, 40)}"`,
    );
  const all = [...main.querySelectorAll("*")].filter((e) => !e.closest("svg") && visible(e));

  for (const element of all) {
    const own = [...element.childNodes].some((n) => n.nodeType === 3 && n.textContent?.trim());
    const style = getComputedStyle(element);
    if (own && style.display !== "inline" && style.overflowX === "visible") {
      if (element.scrollWidth > element.clientWidth + 2) report("text spills out", element);
    }
    if (element.matches("button, input, [role=combobox]") && box(element).right > innerWidth + 1)
      report("off screen", element);
    if (element.matches(".ws-segmented, .style-switch") && box(element).height > 42)
      report("segments too tall", element);
    if (element.matches(".st-switch-track")) {
      const copy = element.closest(".st-row")?.querySelector(".st-row-copy, .st-switch-copy");
      const middle = (box(element).top + box(element).bottom) / 2;
      if (copy && (middle < box(copy).top - 2 || middle > box(copy).bottom + 2))
        report("switch left its row", element.closest(".st-row") ?? element);
    }
    if (element.matches(".st-group")) {
      const edges = [...element.children].filter(visible).map((child) => box(child).left);
      if (Math.max(...edges) - Math.min(...edges) > 1) report("uneven left edge", element);
    }
  }
  const cards = all.filter((e) => e.matches(".st-card")).map(box);
  if (innerWidth < 720 && cards.length > 0) {
    const left = Math.min(...cards.map((card) => card.left)) - box(main).left;
    const right = box(main).right - Math.max(...cards.map((card) => card.right));
    if (Math.abs(left - right) > 2) report(`side margins ${left} and ${right}`, main);
  }
  return found;
}

test("settings pages keep their layout at every window size", async () => {
  test.setTimeout(180_000);
  const h = await launchApp({ locale: "en" });
  try {
    const { page } = h;
    await page.emulateMedia({ reducedMotion: "reduce" });
    await page.getByRole("button", { name: "Settings", exact: true }).click();
    const sections = page.locator("dialog.settings-dialog .section-main");
    await expect(sections.first()).toBeVisible();
    for (const [width, height] of SIZES) {
      await resize(h, width, height);
      const names = (await sections.allTextContents()).map((name) => name.trim());
      expect(names.length).toBeGreaterThan(1);
      for (const [index, name] of names.entries()) {
        // Providers replaces the list of sections with its own.
        if (name === "Providers") continue;
        await sections.nth(index).click();
        await expect(sections.nth(index)).toHaveAttribute("aria-current", "true");
        await expect
          .poll(() => page.evaluate(flaws), { message: `${name} at ${width}x${height}` })
          .toEqual([]);
      }
    }
  } finally {
    await h.close();
  }
});
