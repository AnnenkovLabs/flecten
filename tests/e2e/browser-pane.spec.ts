import { mkdirSync } from "node:fs";
import { join } from "node:path";
import { type ElectronApplication, expect, type Page, test } from "@playwright/test";
import type { BrowserState } from "../../shared/browser";
import {
  chat,
  emit,
  fakeRuntime,
  type Host,
  picture,
  sent,
  VIEWPORT,
} from "./browser-pane-runtime";
import { environmentProblem, launchApp, repoRoot } from "./fixtures";
import { hiddenScreenshot } from "./hidden-screenshot";

/** The pane and the request card against a faked runtime, with a picture of every state. */

const SHOTS = join(repoRoot, ".flecten/lab/shots");

async function resize(app: ElectronApplication, page: Page, width: number, height: number) {
  await app.evaluate(
    ({ BrowserWindow }, size) => {
      BrowserWindow.getAllWindows()[0]?.setContentSize(size.width, size.height);
    },
    { width, height },
  );
  await page.setViewportSize({ width, height });
}

for (const [width, height, split] of [
  [1480, 940, true],
  [1180, 640, false],
] as const) {
  test(`browser pane at ${width}x${height}`, async () => {
    const problem = environmentProblem();
    test.skip(Boolean(problem), problem);
    test.setTimeout(240_000);
    mkdirSync(SHOTS, { recursive: true });
    const h = await launchApp({ locale: "en", reply: "Ready.", firstCalls: [] });
    try {
      const { app, page } = h;
      await app.evaluate(({ BrowserWindow }) => {
        if (process.env.FLECTEN_E2E_PRIVATE_DISPLAY !== "1") return;
        BrowserWindow.getAllWindows()[0]?.restore();
        BrowserWindow.getAllWindows()[0]?.showInactive();
      });
      await page.emulateMedia({ reducedMotion: "reduce" });
      await resize(app, page, width, height);
      await fakeRuntime(app);
      await page.evaluate(() => {
        window.desktop?.agent?.onEvent((event) => {
          if ("sessionId" in event && event.sessionId)
            (window as unknown as { chat: string }).chat = event.sessionId;
        });
      });
      await page.locator("#prompt").fill("Check why the cart total is wrong");
      await page.getByRole("button", { name: "Send", exact: true }).click();
      await expect(page.locator(".msg.user .bubble")).toBeVisible();
      await expect(page.getByRole("button", { name: "Stop", exact: true })).toBeHidden();
      const sessionId = await page.evaluate(() => (window as unknown as { chat: string }).chat);
      const shot = async (name: string) => {
        // A window that is not shown can hand out the frame before the last change.
        await page.waitForTimeout(400);
        await hiddenScreenshot(h, join(SHOTS, `${name}-${width}.png`));
      };
      const pane = page.locator("#pane-browser");
      const headerMore = page.locator('.dock-toggle[aria-label="More"]');
      const sideBySide = page.getByRole("menuitem", {
        name: "Conversation and panel side by side",
      });

      // Opened by hand: the header menu, then beside the conversation where there is room.
      await headerMore.click();
      await page.getByRole("menuitem", { name: "Open browser" }).click();
      if (split) {
        await headerMore.click();
        await sideBySide.click();
      }
      await expect(pane.getByText("Open a page")).toBeVisible();
      if (!split)
        await expect(pane.getByRole("textbox", { name: "Address or search" })).toBeFocused();
      await shot("empty");

      const state: BrowserState = {
        sessionId,
        status: "installing",
        mode: "browse",
        pages: [],
        canGoBack: false,
        canGoForward: false,
        viewport: VIEWPORT,
        openedBy: "agent",
        control: "agent",
        agentWaits: false,
        extensions: true,
        profile: "",
      };
      if (!split) await page.getByRole("tab", { name: "Conversation" }).click();
      await emit(app, {
        kind: "state",
        state: { ...state, install: { name: "Camoufox", received: 64e6, total: 182e6 } },
      });
      if (!split) {
        // A tab with a dot; the person stays in the conversation.
        await expect(page.locator(".msg.user .bubble")).toBeVisible();
        await page.getByRole("tab", { name: /^Browser/ }).click();
      }
      await expect(pane.getByText("64 of 182 MB")).toBeVisible();
      await shot("installing");

      const working: BrowserState = {
        ...state,
        status: "open",
        canGoBack: true,
        pages: [
          {
            id: 1,
            title: "Sign in · Northwind Shop",
            url: "https://shop.example/signin",
            loading: false,
            active: true,
          },
          {
            id: 2,
            title: "Cart · Northwind Shop",
            url: "https://shop.example/cart",
            loading: false,
            active: false,
          },
        ],
        step: { do: "click", subject: "Sign in", x: 640, y: 494 },
      };
      await emit(app, { kind: "state", state: working });
      const data = await picture(page);
      await emit(app, { kind: "frame", sessionId, pageId: 1, data });
      await expect(pane.getByRole("img", { name: "Sign in · Northwind Shop" })).toBeVisible();
      await expect(pane.getByText("Clicks Sign in")).toBeVisible();
      await expect(pane.getByRole("button", { name: "Back", exact: true })).toBeDisabled();
      await shot("agent");
      await pane.getByRole("img").click({ position: { x: 40, y: 40 } });
      expect((await sent(app)).filter((command) => command.action === "input")).toEqual([]);

      /** Pauses the agent and draws one mark with every tool. */
      const draw = async () => {
        await pane.getByRole("button", { name: "Pause and draw" }).click();
        const canvas = pane.locator(".board canvas");
        await expect(canvas).toBeVisible();
        const box = await canvas.boundingBox();
        if (!box) throw new Error("No still picture");
        const at = (x: number, y: number) =>
          [box.x + box.width * x, box.y + box.height * y] as const;
        const drag = async (key: string, from: [number, number], ...to: [number, number][]) => {
          await page.keyboard.press(key);
          await page.mouse.move(...at(...from));
          await page.mouse.down();
          for (const point of to) await page.mouse.move(...at(...point), { steps: 4 });
          await page.mouse.up();
        };
        await drag("b", [0.3, 0.55], [0.7, 0.68]);
        await drag("a", [0.85, 0.35], [0.7, 0.55]);
        await pane.getByRole("button", { name: "Blue" }).click();
        await drag("p", [0.1, 0.3], [0.14, 0.4], [0.2, 0.33], [0.24, 0.42]);
        await pane.getByRole("button", { name: "Green" }).click();
        await page.keyboard.press("t");
        await page.mouse.click(...at(0.62, 0.74));
        await page.keyboard.type("bigger button");
        await page.keyboard.press("Enter");
      };
      const note = pane.getByRole("textbox", { name: "What should change?" });
      const drawings = async () =>
        (await sent(app)).flatMap((command) =>
          command.action === "resume" ? [command.drawing] : [],
        );
      /** The passkey question, the offer to save and the menu, while the person has control. */
      const questions = async (suffix: string) => {
        const mine: BrowserState = { ...working, control: "person", agentWaits: false };
        await emit(app, {
          kind: "state",
          state: {
            ...mine,
            passkey: {
              id: "p",
              site: "github.com",
              create: false,
              logins: [
                { id: "a", username: "oleksandra" },
                { id: "b", username: "o.work@example.com" },
              ],
            },
          },
        });
        await expect(pane.getByText("Sign in to github.com with a passkey?")).toBeVisible();
        await shot(`passkey${suffix}`);
        await pane.getByRole("button", { name: "Not now" }).click();
        await emit(app, {
          kind: "state",
          state: {
            ...mine,
            offerSave: { id: "s", site: "github.com", username: "oleksandra", update: false },
          },
        });
        await shot(`save${suffix}`);
        await pane.getByRole("button", { name: "Never for this site" }).click();
        await pane.getByRole("button", { name: "More" }).click();
        await expect(page.getByRole("menuitemradio", { name: "Work" })).toBeVisible();
        await shot(`menu${suffix}`);
        await page.keyboard.press("Escape");
        await emit(app, { kind: "state", state: working });
      };

      await app.evaluate((_, still) => {
        (globalThis as Host).fakeBrowser.still = still;
      }, data);
      await draw();
      await note.fill("Make the button bigger");
      await shot("draw");
      await page.keyboard.press("Escape");
      await expect(pane.getByText("Throw the drawing away?")).toBeVisible();
      await shot("draw-discard");
      await pane.getByRole("button", { name: "Keep drawing" }).click();
      await pane.getByRole("button", { name: "Continue" }).click();
      await expect.poll(async () => (await drawings()).length).toBe(1);
      const [drawn] = await drawings();
      expect(drawn?.text).toBe("Make the button bigger");
      expect(drawn?.marks.map((entry) => `${entry.kind} ${entry.colour}`)).toEqual([
        "box red",
        "arrow red",
        "pen blue",
        "text green",
      ]);
      // Positions are page pixels, whatever size the picture is shown at.
      expect(Math.abs((drawn?.marks[0]?.points[0]?.x ?? 0) - 0.3 * VIEWPORT.width)).toBeLessThan(4);
      expect(drawn?.picture.length).toBeGreaterThan(1_000);
      if (!split) await page.getByRole("tab", { name: "Conversation" }).click();
      await expect(page.locator(".msg.user .bubble").last()).toContainText(
        "Make the button bigger",
      );
      await expect(page.getByRole("button", { name: "Stop", exact: true })).toBeHidden();
      await shot("draw-sent");
      if (!split) await page.getByRole("tab", { name: /^Browser/ }).click();
      await questions("");

      // The agent asks: the call waits in the chat as a card, the pane shows the same request.
      const request = {
        id: "handoff-1",
        kind: "sign-in" as const,
        site: "shop.example",
        pageId: 1,
        text: "Sign in to the shop so I can check the cart that has your discount",
        picture: data,
      };
      const call = {
        id: "act-handoff",
        name: "browser_act",
        args: { steps: [{ do: "handoff", ask: "sign-in", text: request.text }] },
      };
      const toChat = async () => {
        if (!split) await page.getByRole("tab", { name: "Conversation" }).click();
      };
      const back = async () => {
        if (split) await page.getByRole("button", { name: "Show right panel" }).click();
        else await page.getByRole("tab", { name: /^Browser/ }).click();
      };
      const leave = async () => {
        if (split) await page.getByRole("button", { name: "Hide right panel" }).click();
        else await page.getByRole("tab", { name: "Conversation" }).click();
      };
      const controls = async () =>
        (await sent(app)).flatMap((command) =>
          command.action === "control" ? [command.holder] : [],
        );
      const ask = async (id: string) => {
        await chat(app, [
          {
            type: "session.started",
            sessionId,
            provider: "e2e",
            model: "e2e-model",
            prompt: "Open the cart",
          },
          { type: "turn.started", sessionId, turn: 1 },
          { type: "tool.started", sessionId, call: { ...call, id } },
        ]);
        await emit(app, { kind: "state", state: { ...working, handoff: request } });
      };
      const card = page.locator("section.request");
      await ask(call.id);
      await expect(pane.getByRole("button", { name: "I can't do this" })).toHaveCount(
        split ? 1 : 0,
      );
      await toChat();
      await expect(card.getByRole("button", { name: "Sign in", exact: true })).toBeVisible();
      // A request is said once: the row only says who waits, and nothing says "Working".
      await expect(page.locator(".action-item.is-running")).toContainText("Waiting for you");
      await expect(page.locator(".live-run")).toHaveCount(0);
      await shot("card");
      await page.addStyleTag({ content: "section.request.narrow-check { max-width: 360px }" });
      await card.evaluate((node) => node.classList.add("narrow-check"));
      await shot("card-narrow");
      await card.evaluate((node) => node.classList.remove("narrow-check"));
      if (!split) {
        await back();
        await shot("handoff");
        await toChat();
      }

      // One click on the card, here on its picture, opens the browser and takes control.
      const box = await card.locator("img").boundingBox();
      if (!box) throw new Error("The card has no picture");
      await page.mouse.click(box.x + box.width / 2, box.y + box.height / 2);
      await expect(pane.getByRole("button", { name: "Done, continue" })).toBeVisible();
      await expect(pane.getByRole("button", { name: "Back", exact: true })).toBeEnabled();
      await shot("handoff-taken");
      await pane.getByRole("img").click({ position: { x: 200, y: 160 } });
      await expect
        .poll(async () => (await sent(app)).some((command) => command.action === "input"))
        .toBe(true);

      // Leaving is not finishing: the request and the control stay.
      await leave();
      await expect(card.getByRole("button", { name: "Done", exact: true })).toBeVisible();
      expect(await controls()).toEqual(["person"]);
      await shot("card-active");
      await card.getByRole("button", { name: "Done", exact: true }).click();
      await expect.poll(controls).toEqual(["person", "agent"]);
      const outcome = { kind: "sign-in", site: "shop.example", outcome: "done" };
      await chat(app, [
        {
          type: "tool.finished",
          sessionId,
          call,
          result: {
            ok: true,
            output: "Done: 1 of 1 steps.",
            durationMs: 4_000,
            data: { handoffs: [outcome] },
          },
        },
      ]);
      await expect(page.getByText("Signed in on shop.example")).toBeVisible();
      await expect(card).toHaveCount(0);
      await shot("card-done");

      // Without a request, leaving the tab or closing the pane gives the page back.
      await back();
      await pane.getByRole("button", { name: "Take control" }).click();
      await expect(pane.getByText("You control the browser. The agent is waiting.")).toBeVisible();
      await shot("person");
      await leave();
      await expect(page.getByText("The agent controls the browser again.")).toBeVisible();
      await expect.poll(controls).toEqual(["person", "agent", "person", "agent"]);
      await back();
      await expect(pane.getByRole("button", { name: "Take control" })).toBeVisible();

      await pane.getByRole("button", { name: "Logins" }).click();
      const dialog = page.getByRole("dialog");
      await expect(dialog.getByText("github.com")).toBeVisible();
      await shot("logins-saved");
      await dialog.getByRole("button", { name: "Import from a browser" }).click();
      await shot("logins-sources");
      await dialog.getByRole("button", { name: /Google Chrome/ }).click();
      await expect(dialog.getByText("All sites (3,000)")).toBeVisible();
      await dialog.getByText("github.com").click();
      await dialog.getByText("figma.com").click();
      await expect(dialog.getByRole("button", { name: "Import 2 sites" })).toBeEnabled();
      await shot("import");
      await page.keyboard.press("Escape");

      await emit(app, {
        kind: "state",
        state: {
          ...working,
          mode: "devtools",
          profile: "Work",
          extensions: false,
          step: { do: "read" },
          pages: [working.pages[1] && { ...working.pages[1], active: true }],
        },
      });
      await emit(app, { kind: "frame", sessionId, pageId: 2, data });
      await pane.getByRole("button", { name: "Network" }).click();
      await expect(pane.getByText("https://cdn.shop.example/hero.webp")).toBeVisible();
      await shot("devtools");
      await pane.getByRole("button", { name: "Console" }).click();
      await expect(pane.getByText(/TypeError/)).toBeVisible();
      await shot("devtools-console");

      // The first offer to bring logins sits over the page and blocks nothing.
      await app.evaluate(() => {
        (globalThis as Host).fakeBrowser.offer = true;
      });
      await page.reload();
      await expect(page.locator(".msg.user .bubble").first()).toBeVisible();
      if (!split) await back();
      await expect(pane.getByRole("button", { name: "Not now" })).toBeVisible();
      await emit(app, { kind: "frame", sessionId, pageId: 2, data });
      await shot("offer");

      // The same new states, card and pane in daylight.
      await page.locator(".side-user button.user-settings").click();
      const settings = page.locator("dialog.settings-dialog");
      await settings.getByRole("button", { name: "Themes", exact: true }).click();
      await settings.getByRole("button", { name: "Daylight", exact: true }).click();
      await page.keyboard.press("Escape");
      await expect(settings).toBeHidden();
      await pane.getByRole("button", { name: "Not now" }).click();
      await draw();
      await shot("draw-light");
      await page.keyboard.press("Escape");
      await shot("draw-discard-light");
      await pane.getByRole("button", { name: "Discard" }).click();
      await expect(note).toBeHidden();
      await questions("-light");
      await ask("act-light");
      await toChat();
      await expect(card).toBeVisible();
      // The palette change is animated.
      await page.waitForTimeout(800);
      await shot("card-light");
      if (!split) await back();
      await emit(app, { kind: "frame", sessionId, pageId: 1, data });
      await shot("handoff-light");

      expect(h.consoleErrors).toEqual([]);
    } finally {
      await h.close();
    }
  });
}
