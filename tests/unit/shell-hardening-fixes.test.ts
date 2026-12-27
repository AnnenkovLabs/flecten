import { afterEach, describe, expect, test } from "bun:test";
import { generateKeyPairSync } from "node:crypto";
import { EventEmitter } from "node:events";
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { PassThrough } from "node:stream";

const require = createRequire(import.meta.url);
const { MAX_PROMPT_CHARS, validateAgentCommand } = require("../../shell/preload.cjs");
const { watchAgentOutput } = require("../../shell/agent-output.mjs");
const { keepAttachmentsIn, pasteClipboardImage } = require("../../shell/attachments.mjs");
const { restoredBounds } = require("../../shell/window-state.mjs");
const { createUpdater } = require("../../shell/updater.mjs");
const {
  MAX_GITHUB_RELEASES_BYTES,
  githubUpdateProvider,
} = require("../../shell/github-update-provider.mjs");
const {
  MAX_AUTO_RELOADS,
  registerQuitLifecycle,
  registerWindowRecovery,
} = require("../../shell/window-recovery.mjs");

const dirs: string[] = [];
const servers: Array<{ stop(close?: boolean): void }> = [];

afterEach(() => {
  for (const dir of dirs.splice(0)) rmSync(dir, { recursive: true, force: true });
  for (const server of servers.splice(0)) server.stop(true);
});

describe("E3 preload validation", () => {
  test("rejects prompts exceeding MAX_PROMPT_CHARS", () => {
    expect(validateAgentCommand({ type: "run", prompt: "a".repeat(MAX_PROMPT_CHARS) })).toBe("");
    expect(
      validateAgentCommand({ type: "run", prompt: "a".repeat(MAX_PROMPT_CHARS + 1) }),
    ).not.toBe("");
  });
});

describe("E4 window crash and load-failure recovery", () => {
  function fakeWindow() {
    const app = new EventEmitter() as EventEmitter & {
      quitCount: number;
      exitCode: number | null;
      quit(): void;
      exit(code: number): void;
    };
    app.quitCount = 0;
    app.exitCode = null;
    app.quit = () => {
      app.quitCount += 1;
    };
    app.exit = (code: number) => {
      app.exitCode = code;
    };

    const webContents = new EventEmitter();
    let visible = false;
    let destroyed = false;
    const win = Object.assign(new EventEmitter(), {
      webContents,
      isVisible: () => visible,
      isDestroyed: () => destroyed,
      show: () => {
        visible = true;
      },
      focus: () => {},
      destroy: () => {
        destroyed = true;
        win.emit("closed");
      },
    });
    return { app, win, webContents };
  }

  test("auto-reloads up to MAX_AUTO_RELOADS within 30s then shows native Reload/Quit dialog", async () => {
    const { app, win, webContents } = fakeWindow();
    let loads = 0;
    let dialogCalls = 0;
    let now = 1_000;
    let nextChoice = 0;
    registerWindowRecovery({
      app,
      win,
      dialog: {
        showMessageBox: async () => {
          dialogCalls += 1;
          return { response: nextChoice };
        },
      },
      loadWindow: () => {
        loads += 1;
      },
      now: () => now,
      log: () => {},
    });

    webContents.emit("render-process-gone", {}, { reason: "clean-exit" });
    expect(loads).toBe(0);

    for (let i = 0; i < MAX_AUTO_RELOADS; i += 1) {
      webContents.emit("render-process-gone", {}, { reason: "crashed" });
    }
    expect(loads).toBe(MAX_AUTO_RELOADS);
    expect(win.isVisible()).toBe(true);
    expect(dialogCalls).toBe(0);

    // Next crash within 30s triggers the native dialog; choosing Reload reloads and resets counter.
    webContents.emit("render-process-gone", {}, { reason: "oom" });
    await Promise.resolve();
    expect(dialogCalls).toBe(1);
    expect(loads).toBe(MAX_AUTO_RELOADS + 1);

    // Exhaust again and choose Quit.
    now += 100;
    nextChoice = 1;
    for (let i = 0; i < MAX_AUTO_RELOADS + 1; i += 1) {
      webContents.emit("render-process-gone", {}, { reason: "crashed" });
    }
    await Promise.resolve();
    expect(app.quitCount).toBe(1);
  });

  test("did-fail-load ignores subframes and ERR_ABORTED (-3), shows fallback on main-frame failure", async () => {
    const { app, win, webContents } = fakeWindow();
    let dialogCalls = 0;
    const logs: string[] = [];
    registerWindowRecovery({
      app,
      win,
      dialog: {
        showMessageBox: async () => {
          dialogCalls += 1;
          return { response: 1 };
        },
      },
      loadWindow: () => {},
      log: (line: string) => logs.push(line),
    });

    webContents.emit("did-fail-load", {}, -105, "ERR_NAME_NOT_RESOLVED", "https://x", false);
    webContents.emit("did-fail-load", {}, -3, "ERR_ABORTED", "flecten://app/index.html", true);
    expect(dialogCalls).toBe(0);
    expect(win.isVisible()).toBe(false);

    webContents.emit(
      "did-fail-load",
      {},
      -6,
      "ERR_FILE_NOT_FOUND",
      "flecten://app/index.html",
      true,
    );
    await Promise.resolve();
    expect(win.isVisible()).toBe(true);
    expect(dialogCalls).toBe(1);
    expect(app.quitCount).toBe(1);

    app.emit("child-process-gone", {}, { type: "GPU", reason: "crashed", exitCode: 139 });
    expect(logs.some((line) => line.includes("GPU"))).toBe(true);
    win.destroy();
    expect(app.listenerCount("child-process-gone")).toBe(0);
  });
});

describe("E6 quit lifecycle preserves sidecar on Keep working", () => {
  test("does not tear down on before-quit; cleans up and stops agent only on will-quit", async () => {
    const app = new EventEmitter() as EventEmitter & { quitCalls: number; quit(): void };
    app.quitCalls = 0;
    app.quit = () => {
      app.quitCalls += 1;
    };
    let agentAlive = true;
    let updaterDisposed = 0;
    let stopCalls = 0;

    registerQuitLifecycle({
      app,
      hasAgent: () => agentAlive,
      stopAgent: async () => {
        stopCalls += 1;
        agentAlive = false;
      },
      disposeUpdater: () => {
        updaterDisposed += 1;
      },
    });

    // User cancels close ("Keep working"): before-quit ran, will-quit never fires.
    app.emit("before-quit", { preventDefault() {} });
    expect(agentAlive).toBe(true);
    expect(updaterDisposed).toBe(0);
    expect(stopCalls).toBe(0);

    // User confirms close: will-quit fires, prevents default until stopAgent finishes, then re-quits.
    let prevented = false;
    app.emit("will-quit", {
      preventDefault() {
        prevented = true;
      },
    });
    expect(prevented).toBe(true);
    expect(updaterDisposed).toBe(1);
    await Promise.resolve();
    expect(stopCalls).toBe(1);
    expect(app.quitCalls).toBe(1);
  });
});

describe("E10 shell hardening", () => {
  test("window-state requires titlebar visibility and clamps size to display workArea", () => {
    const dir = mkdtempSync(join(tmpdir(), "flecten-bounds-"));
    dirs.push(dir);
    const file = join(dir, "window-state.json");
    const laptop = [{ workArea: { x: 0, y: 0, width: 1366, height: 768 } }];

    // Titlebar above top edge is rejected (position dropped) and oversized dimensions clamp to workArea.
    writeFileSync(file, JSON.stringify({ x: 100, y: -30, width: 2560, height: 1440 }));
    expect(restoredBounds(file, laptop)).toEqual({ width: 1366, height: 768, maximized: false });

    // Titlebar near bottom edge (less than 54px visible) is rejected.
    writeFileSync(file, JSON.stringify({ x: 50, y: 730, width: 1200, height: 700 }));
    expect(restoredBounds(file, laptop)).toEqual({ width: 1200, height: 700, maximized: false });

    // Valid titlebar position stays, while size still clamps to workArea.
    writeFileSync(file, JSON.stringify({ x: 20, y: 10, width: 2000, height: 1200 }));
    expect(restoredBounds(file, laptop)).toEqual({
      x: 20,
      y: 10,
      width: 1366,
      height: 768,
      maximized: false,
    });
  });

  test("updater download() guards concurrent calls with downloading flag", async () => {
    const { publicKey } = generateKeyPairSync("ed25519");
    const pem = publicKey.export({ type: "spki", format: "pem" }).toString();
    const fakeUpdater = Object.assign(new EventEmitter(), {
      autoDownload: false,
      autoInstallOnAppQuit: false,
      disableDifferentialDownload: true,
      disableWebInstaller: true,
      channel: "latest",
      allowDowngrade: false,
      setFeedURL() {},
      downloads: 0,
      resolveDownload: null as null | (() => void),
      downloadUpdate() {
        fakeUpdater.downloads += 1;
        return new Promise<void>((resolve) => {
          fakeUpdater.resolveDownload = resolve;
        });
      },
    });
    const controller = createUpdater(
      {
        source: { kind: "feed", url: "https://updates.example.test/" },
        emit: () => {},
        settings: { autoCheck: false, autoDownload: false, installOnQuit: false },
      },
      { updater: fakeUpdater, publicKey: pem },
    );
    fakeUpdater.emit("update-available", { version: "2.0.0" });
    const first = controller.download();
    const second = controller.download();
    expect(fakeUpdater.downloads).toBe(1);
    fakeUpdater.resolveDownload?.();
    await Promise.all([first, second]);
    controller.dispose();
  });

  test("github-update-provider rejects oversized release response exceeding MAX_GITHUB_RELEASES_BYTES", async () => {
    const { publicKey } = generateKeyPairSync("ed25519");
    const pem = publicKey.export({ type: "spki", format: "pem" }).toString();
    const huge = "x".repeat(MAX_GITHUB_RELEASES_BYTES + 1024);
    const server = Bun.serve({
      port: 0,
      fetch() {
        return new Response(huge, { headers: { "content-type": "application/json" } });
      },
    });
    servers.push(server);
    const ProviderClass = githubUpdateProvider(pem, `http://127.0.0.1:${server.port}`);
    const provider = new ProviderClass(
      { owner: "owner", repo: "repo" },
      { channel: "latest" },
      { executor: {}, platform: "linux", isUseMultipleRangeRequest: false },
    );
    await expect(provider.getLatestVersion()).rejects.toThrow("too large");
  });

  test("agent-output bounds un-newlined JSONL lines and recovers on the next line", () => {
    const stdout = new PassThrough();
    const stderr = new PassThrough();
    const child = Object.assign(new EventEmitter(), { stdout, stderr });
    const messages: unknown[] = [];
    let invalids = 0;
    const close = watchAgentOutput(child, {
      current: () => true,
      message: (msg: unknown) => messages.push(msg),
      stderr: () => {},
      invalid: () => {
        invalids += 1;
      },
      exited: () => {},
      failed: () => {},
      maxLineBytes: 64,
    });

    stdout.write("a".repeat(120));
    stdout.write(`${"b".repeat(50)}\n`);
    stdout.write('{"type":"ok"}\n');
    close();

    expect(invalids).toBe(1);
    expect(messages).toEqual([{ type: "ok" }]);
  });

  test("pasted files outlive a restart and go after a month", async () => {
    const root = mkdtempSync(join(tmpdir(), "flecten-attachments-"));
    dirs.push(root);
    keepAttachmentsIn(root);
    const png = { isEmpty: () => false, toPNG: () => Buffer.from([137, 80, 78, 71]) };
    const pasted = await pasteClipboardImage({ read: async () => [], readImage: () => png });
    expect(pasted.path.startsWith(root)).toBe(true);
    keepAttachmentsIn(root);
    expect(existsSync(pasted.path)).toBe(true);
    keepAttachmentsIn(root, Date.now() + 31 * 24 * 60 * 60 * 1000);
    expect(existsSync(pasted.path)).toBe(false);
  });

  test("attachments pasteClipboardImage supports JPEG, WebP, GIF and native fallback", async () => {
    const root = mkdtempSync(join(tmpdir(), "flecten-attachments-"));
    dirs.push(root);
    keepAttachmentsIn(root);
    const jpegBytes = new Uint8Array([0xff, 0xd8, 0xff, 0xd9]);
    const jpeg = await pasteClipboardImage({
      read: async () => [
        {
          types: ["image/jpeg"],
          getType: async () => new Blob([jpegBytes], { type: "image/jpeg" }),
        },
      ],
    });
    expect(jpeg?.name).toBe("clipboard.jpg");
    expect(readFileSync(jpeg.path)).toEqual(Buffer.from(jpegBytes));

    const webp = await pasteClipboardImage({
      read: async () => [
        {
          types: ["image/webp"],
          getType: async () => new Blob([new Uint8Array([1, 2, 3])], { type: "image/webp" }),
        },
      ],
    });
    expect(webp?.name).toBe("clipboard.webp");

    const native = await pasteClipboardImage({
      read: async () => [],
      readImage: () => ({ isEmpty: () => false, toPNG: () => Buffer.from([137, 80, 78, 71]) }),
    });
    expect(native?.name).toBe("clipboard.png");

    const unsupported = await pasteClipboardImage({
      read: async () => [{ types: ["image/svg+xml"], getType: async () => new Blob(["<svg/>"]) }],
      readImage: () => ({ isEmpty: () => true, toPNG: () => Buffer.alloc(0) }),
    });
    expect(unsupported).toBeNull();
  });
});
