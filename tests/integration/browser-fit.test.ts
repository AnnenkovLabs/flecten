import { afterAll, beforeAll, describe, expect, test } from "bun:test";
import { mkdir, mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { browserCommand } from "../../src/browser/command";
import { emulate } from "../../src/browser/devtools/emulate";
import { installedBrowser } from "../../src/browser/installed";
import { openVault } from "../../src/browser/logins";
import { BrowserService } from "../../src/browser/service";

/** The vault must never reach the system keychain or the real home from a test. */
const ISOLATED = ["FLECTEN_SECRET_BACKEND", "HOME", "USERPROFILE"] as const;

describe.skipIf(!installedBrowser())("the page takes the shape of the pane", () => {
  const before = ISOLATED.map((name) => [name, process.env[name]] as const);
  let folder: string;
  let service: BrowserService;

  beforeAll(async () => {
    folder = await mkdtemp(join(tmpdir(), "flb-"));
    process.env.FLECTEN_SECRET_BACKEND = "file";
    process.env.HOME = folder;
    process.env.USERPROFILE = folder;
    // Chrome on Windows refuses to be driven when the profile has no local data folder.
    await mkdir(join(folder, "AppData", "Local"), { recursive: true });
    const emit = () => undefined;
    service = new BrowserService({ vault: openVault(folder), installDir: folder, emit });
  });

  afterAll(async () => {
    await service.dispose();
    await rm(folder, { recursive: true, force: true });
    for (const [name, value] of before) {
      if (value === undefined) delete process.env[name];
      else process.env[name] = value;
    }
  });

  const sessionId = "fit";
  const watch = (width: number, height: number) =>
    browserCommand(service, { action: "watch", sessionId, width, height });
  const inner = () => service.session(sessionId)?.active()?.page.evaluate("innerHeight");
  const after = async (height: number) => {
    while ((await inner()) !== height) await Bun.sleep(50);
    return service.session(sessionId)?.state().viewport;
  };

  test("keeps the width, bounds the height, and leaves an emulated screen alone", async () => {
    await service.open(sessionId, "devtools", undefined, "person", AbortSignal.timeout(30_000));
    await watch(800, 1_000);
    expect(await after(1_600)).toEqual({ width: 1280, height: 1600 });
    await watch(1_000, 750);
    expect(await after(960)).toEqual({ width: 1280, height: 960 });
    await watch(1_000, 200);
    await after(600);
    // A new tab starts in the shape the others have.
    await service.session(sessionId)?.newTab();
    expect(await inner()).toBe(600);

    const tab = await service.session(sessionId)?.tab();
    if (!tab) throw new Error("No tab.");
    const cdp = await tab.page.context().newCDPSession(tab.page);
    await emulate(tab.page, cdp, { width: 390, height: 844 });
    await watch(1_000, 750);
    await Bun.sleep(600);
    expect(await inner()).toBe(844);
  }, 55_000);
});
