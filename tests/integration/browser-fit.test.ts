import { afterAll, beforeAll, describe, expect, test } from "bun:test";
import { emulate } from "../../js/browser/devtools/emulate";
import { browserHost, chrome, type TestBrowserHost } from "../helpers/browser-host";

describe.skipIf(!chrome)("the page takes the shape of the pane", () => {
  let browser: TestBrowserHost;
  const sessionId = "fit";
  const session = () => browser.host.session(sessionId);

  beforeAll(async () => {
    browser = await browserHost();
  });
  afterAll(() => browser.close());

  const watch = (width: number, height: number) =>
    browser.pane({ action: "watch", sessionId, width, height });
  const inner = () => session()?.active()?.page.evaluate("innerHeight");
  const after = async (height: number) => {
    while ((await inner()) !== height) await Bun.sleep(50);
    return session()?.state().viewport;
  };

  test("keeps the width, bounds the height, and leaves an emulated screen alone", async () => {
    await browser.open(sessionId, undefined, { openedBy: "person" });
    await watch(800, 1_000);
    expect(await after(1_600)).toEqual({ width: 1280, height: 1600 });
    await watch(1_000, 750);
    expect(await after(960)).toEqual({ width: 1280, height: 960 });
    await watch(1_000, 200);
    await after(600);
    // A new tab starts in the shape the others have.
    await session()?.newTab();
    expect(await inner()).toBe(600);

    const tab = await session()?.tab();
    if (!tab) throw new Error("No tab.");
    const cdp = await tab.page.context().newCDPSession(tab.page);
    await emulate(tab.page, cdp, { width: 390, height: 844 });
    await watch(1_000, 750);
    await Bun.sleep(600);
    expect(await inner()).toBe(844);
  }, 55_000);
});
