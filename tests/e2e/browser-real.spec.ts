import { existsSync, mkdtempSync, rmSync } from "node:fs";
import { createServer } from "node:http";
import type { AddressInfo } from "node:net";
import { tmpdir } from "node:os";
import { delimiter, join } from "node:path";
import { expect, type Page, test } from "@playwright/test";
import { environmentProblem, launchApp, repoRoot } from "./fixtures";
import { hiddenScreenshot } from "./hidden-screenshot";

/** The window, the runtime and a real Chrome together, on a page of this computer. */

const PAGE = `<!doctype html><title>Shop</title><body style="margin:0;font:20px sans-serif">
<h1>Sign in</h1><form action="/in"><input name="user" aria-label="Name" autofocus style="position:fixed;left:100px;top:100px;width:400px;height:60px">
<button style="position:fixed;left:100px;top:200px;width:400px;height:60px">Go in</button></form>`;

/** Browsers that the runtime would find: on the PATH, or where Windows and macOS install them. */
const CHROMES = [
  ...(process.env.PATH ?? "")
    .split(delimiter)
    .flatMap((dir) =>
      ["google-chrome-stable", "google-chrome", "chromium", "chromium-browser"].map((name) =>
        join(dir, name),
      ),
    ),
  "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
  join(process.env.ProgramFiles ?? "", "Google/Chrome/Application/chrome.exe"),
];
const hasChrome = () => CHROMES.some((path) => existsSync(path));

/** Clicks the page at a position of the page itself, as a person does on its picture. */
async function clickPage(page: Page, x: number, y: number) {
  const canvas = page.locator("#pane-browser canvas").first();
  const box = await canvas.boundingBox();
  const width = await canvas.evaluate((node) => (node as HTMLCanvasElement).width);
  if (!box) throw new Error("The page is not shown.");
  const scale = box.width / PAGE_WIDTH;
  expect(width).toBeGreaterThan(0);
  await page.mouse.click(box.x + x * scale, box.y + y * scale);
}
const PAGE_WIDTH = 1280;

test("a request card hands a real page over and the agent goes on", async () => {
  const problem = environmentProblem();
  test.skip(Boolean(problem), problem);
  test.skip(!hasChrome(), "No Chrome on this computer.");
  test.setTimeout(150_000);
  const visits: string[] = [];
  const site = createServer((request, response) => {
    visits.push(request.url ?? "");
    const inside = request.url?.startsWith("/in");
    response.setHeader("content-type", "text/html");
    response.end(inside ? "<title>Inside</title><h1>Welcome</h1><button>Pay</button>" : PAGE);
  });
  await new Promise<void>((done) => site.listen(0, "127.0.0.1", done));
  const url = `http://127.0.0.1:${(site.address() as AddressInfo).port}/`;
  const text = "Sign in to the shop so I can see the cart";
  const home = mkdtempSync(join(tmpdir(), "flecten-e2e-home-"));
  const h = await launchApp({
    home,
    locale: "en",
    conversation: false,
    reply: "I am in.",
    permissionRules: [{ action: "network", policy: "allow" }],
    firstCalls: [
      { name: "browser_open", arguments: { mode: "devtools", url } },
      {
        turn: 1,
        name: "browser_act",
        arguments: { steps: [{ do: "handoff", ask: "sign-in", text }] },
      },
    ],
  });
  const shot = async (name: string) => {
    const folder = join(repoRoot, ".flecten/lab/shots");
    if (!existsSync(folder)) return;
    await h.page.waitForTimeout(600);
    await hiddenScreenshot(h, join(folder, `real-${name}.png`));
  };
  try {
    const { page } = h;
    await page.emulateMedia({ reducedMotion: "reduce" });
    await h.app.evaluate(({ BrowserWindow }) =>
      BrowserWindow.getAllWindows()[0]?.setContentSize(1480, 940),
    );
    await page.setViewportSize({ width: 1480, height: 940 });
    await page.locator("#prompt").fill("Open the shop");
    await page.getByRole("button", { name: "Send", exact: true }).click();
    const signIn = page.locator(".thread, main").getByRole("button", { name: "Sign in" }).first();
    await expect(signIn).toBeVisible({ timeout: 60_000 });
    await shot("card");
    await signIn.click();
    await expect(page.locator("#pane-browser")).toBeVisible();
    await expect(page.getByText("You control the browser")).toBeVisible();
    await expect(page.getByText("Bring your logins")).toBeHidden();
    await shot("taken");
    await clickPage(page, 300, 130);
    await page.keyboard.type("ann");
    await clickPage(page, 300, 230);
    await expect.poll(() => visits.some((visit) => visit === "/in?user=ann")).toBe(true);
    await page.getByRole("button", { name: "Done, continue" }).click();
    await page.getByRole("tab", { name: "Conversation" }).click();
    await expect(page.getByText("Signed in on 127.0.0.1")).toBeVisible();
    await expect(page.getByText("I am in.").first()).toBeVisible();
    await shot("done");
  } finally {
    await h.close();
    site.closeAllConnections();
    site.close();
    rmSync(home, { recursive: true, force: true });
  }
});
