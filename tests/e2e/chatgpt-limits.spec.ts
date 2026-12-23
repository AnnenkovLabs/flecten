import { expect, test } from "@playwright/test";
import type { ChatGptState } from "../../shared/chatgpt";
import { type ElectronApplication, environmentProblem, launchApp } from "./fixtures";

const HOUR = 3_600_000;
const SIZES = [
  { width: 1480, height: 940 },
  { width: 1180, height: 640 },
];

function accounts(now: number): ChatGptState {
  return {
    activeId: "work",
    login: { state: "idle" },
    accounts: [
      {
        id: "work",
        email: "oleksandra.kovalenko-longname@example-company.com",
        plan: "pro",
        priority: "burn_first",
        state: "ready",
        windows: [
          { minutes: 300, usedPercent: 28, resetAt: now + 2 * HOUR },
          { minutes: 10_080, usedPercent: 85, resetAt: now + 72 * HOUR },
        ],
      },
      {
        id: "home",
        email: "home@example.com",
        plan: "plus",
        priority: "normal",
        state: "limited",
        limitedUntil: now + HOUR,
        windows: [
          { minutes: 300, usedPercent: 100, resetAt: now + HOUR },
          { minutes: 10_080, usedPercent: 60, resetAt: now + 96 * HOUR },
        ],
      },
    ],
  };
}

/** The core side is injected: chatgpt commands are answered here, the rest reach the core. */
async function fakeChatGpt(app: ElectronApplication, state: ChatGptState): Promise<void> {
  await app.evaluate(({ BrowserWindow, ipcMain }, chatgpt) => {
    const core = ipcMain.listeners("agent:command");
    ipcMain.removeAllListeners("agent:command");
    ipcMain.on("agent:command", (event, command) => {
      if (!String(command?.type).startsWith("chatgpt.")) {
        for (const listener of core) listener(event, command);
        return;
      }
      const { requestId } = command;
      event.sender.send("agent:event", { type: "response", requestId, ok: true, chatgpt });
    });
    BrowserWindow.getAllWindows()[0]?.webContents.send("agent:event", {
      type: "chatgpt.changed",
      state: chatgpt,
    });
  }, state);
}

test("the sidebar shows what is left of the ChatGPT limits", async () => {
  const problem = environmentProblem();
  test.skip(Boolean(problem), problem);
  const h = await launchApp({ locale: "en", user: "Oleksandra Kovalenko" });
  try {
    const { page, app } = h;
    await page.emulateMedia({ reducedMotion: "reduce" });
    const meter = page.locator(".side-user button.chatgpt-meter");
    await expect(page.locator(".side-user button.user-profile")).toBeVisible();
    await expect(meter).toHaveCount(0);

    const state = accounts(Date.now());
    await fakeChatGpt(app, state);
    await expect(meter).toHaveText(/5h\s*72%\s*7d\s*15%/);
    await expect(meter).toHaveAccessibleName("ChatGPT limits. 5 hours: 72% left. Week: 15% left");
    await expect(meter.locator('[data-tone="warning"]')).toHaveText("15%");
    await expect(meter).toHaveAttribute("data-tooltip", /5 hours: resets .*\nWeek: resets on /);

    for (const locale of ["en", "ru"]) {
      if (locale === "ru") {
        await page.evaluate(() => localStorage.setItem("flecten.locale", "ru"));
        await page.reload();
        await expect(page.locator(".side-user button.user-profile")).toBeVisible();
        await app.evaluate(({ BrowserWindow }, chatgpt) => {
          BrowserWindow.getAllWindows()[0]?.webContents.send("agent:event", {
            type: "chatgpt.changed",
            state: chatgpt,
          });
        }, state);
      }
      for (const size of SIZES) {
        await app.evaluate(({ BrowserWindow }, dimensions) => {
          BrowserWindow.getAllWindows()[0]?.setContentSize(dimensions.width, dimensions.height);
        }, size);
        await page.setViewportSize(size);
        await page.evaluate(() => document.fonts.ready.then(() => true));
        await expect(meter).toBeInViewport();

        const boxes = await page.locator(".side-user").evaluate((footer) =>
          ["button.user-profile", "button.chatgpt-meter", "button.user-settings"].map((part) => {
            const { left, right, height } = (
              footer.querySelector(part) as Element
            ).getBoundingClientRect();
            return { left, right, height, inset: footer.getBoundingClientRect().right - right };
          }),
        );
        const [profile, limits, settings] = boxes as [
          (typeof boxes)[0],
          (typeof boxes)[0],
          (typeof boxes)[0],
        ];
        expect(limits.left).toBeGreaterThanOrEqual(profile.right);
        expect(settings.left).toBeGreaterThanOrEqual(limits.right);
        expect(Math.min(profile.height, limits.height, settings.height)).toBeGreaterThanOrEqual(36);
        expect(settings.inset).toBeLessThanOrEqual(16);

        const suffix = `${locale}-${size.width}x${size.height}`;
        await page.mouse.move(1, 1);
        await page.screenshot({ path: test.info().outputPath(`meter-${suffix}.png`) });
        await meter.click();
        const popover = page.getByRole("dialog", { name: /ChatGPT/ });
        await expect(popover.locator("li")).toHaveCount(2);
        await expect(popover.locator("li").first()).toContainText(
          locale === "en" ? "In use" : "Используется",
        );
        await expect(popover.locator("li").last()).toContainText(
          locale === "en" ? "Limit reached, back at" : "Лимит исчерпан",
        );
        await expect(popover.locator("progress").first()).toHaveAttribute("value", "72");
        await expect(popover.locator("progress")).toHaveCount(4);
        await expect(popover).toBeInViewport({ ratio: 1 });
        await page.screenshot({ path: test.info().outputPath(`popover-${suffix}.png`) });
        const pooled = popover.getByRole("checkbox");
        // Pro counts as 20/3 of Plus: (72 * 20/3 + 0) / (23/3) and (15 * 20/3 + 40) / (23/3).
        await pooled.check();
        await expect(meter).toHaveText(/63%.*18%/s);
        await page.screenshot({ path: test.info().outputPath(`pooled-${suffix}.png`) });
        await pooled.uncheck();
        await expect(meter).toHaveText(/72%.*15%/s);
        await page.keyboard.press("Escape");
        await expect(popover).toHaveCount(0);
        await expect(meter).toBeFocused();
      }
    }
    expect(h.consoleErrors).toEqual([]);
  } finally {
    await h.close();
  }
});
