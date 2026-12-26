import { describe, expect, test } from "bun:test";
import { createRequire } from "node:module";

const require = createRequire(import.meta.url);
const { createShellTelemetry, classifyUpdaterError } = require("../../shell/telemetry.mjs") as {
  classifyUpdaterError(message?: string): string;
  createShellTelemetry(options: { sendToAgent: (command: unknown) => void; packaged: boolean }): {
    onStatus(message: { update?: { channel?: string } }): void;
    attachWindow(win: unknown): void;
    wrapDialog<T extends Record<string, (...args: unknown[]) => unknown>>(dialog: T): T;
  };
};

const { mapUpdaterEvent } = require("../../shell/updater.mjs") as {
  mapUpdaterEvent(event: string, payload: unknown): { code?: string } | null;
};

describe("PostHog v0.2.7 error fixes", () => {
  test("classifyUpdaterError buckets network, signature, and manifest failures by code", () => {
    expect(classifyUpdaterError("HTTP_ERROR_503")).toBe("network");
    expect(classifyUpdaterError("net::ERR_INTERNET_DISCONNECTED")).toBe("network");
    expect(classifyUpdaterError("ENOTFOUND")).toBe("network");
    expect(classifyUpdaterError("ERR_UPDATER_INVALID_SIGNATURE")).toBe("signature");
    expect(classifyUpdaterError("ERR_CHECKSUM_MISMATCH")).toBe("checksum");
    expect(classifyUpdaterError("ERR_UPDATER_CHANNEL_FILE_NOT_FOUND")).toBe("manifest");
    expect(classifyUpdaterError("ERR_SOMETHING_NEW")).toBe("unknown");
    expect(classifyUpdaterError(undefined)).toBe("unknown");
  });

  test("an updater error keeps its code on the way to the status", () => {
    const thrown = (error: Error) => mapUpdaterEvent("error", error)?.code;
    expect(thrown(Object.assign(new Error("x"), { code: "ERR_CHECKSUM_MISMATCH" }))).toBe(
      "ERR_CHECKSUM_MISMATCH",
    );
    expect(thrown(new TypeError("fetch failed", { cause: { code: "ECONNRESET" } }))).toBe(
      "ECONNRESET",
    );
    expect(thrown(new Error("net::ERR_TIMED_OUT"))).toBe("net::ERR_TIMED_OUT");
    expect(thrown(new Error("something unexpected"))).toBeUndefined();
  });

  test("wrapDialog suppresses renderer_unresponsive during OS dialogs while preserving real freezes", async () => {
    const sent: Array<{ event: string; properties: Record<string, unknown> }> = [];
    const shell = createShellTelemetry({
      sendToAgent: (cmd) => sent.push(cmd as (typeof sent)[number]),
      packaged: true,
    });
    shell.onStatus({ update: { channel: "beta" } });

    const winListeners = new Map<string, (...args: unknown[]) => void>();
    shell.attachWindow({
      on: (ev: string, fn: (...args: unknown[]) => void) => winListeners.set(ev, fn),
      webContents: { on: () => undefined },
    });

    let finishDialog!: () => void;
    const dialog = shell.wrapDialog({
      showOpenDialog: () =>
        new Promise<{ canceled: boolean; filePaths: string[] }>((resolve) => {
          finishDialog = () => resolve({ canceled: true, filePaths: [] });
        }),
    });

    const pending = dialog.showOpenDialog();
    winListeners.get("unresponsive")?.();
    winListeners.get("responsive")?.();
    finishDialog();
    await pending;
    expect(sent).toHaveLength(0);

    winListeners.get("unresponsive")?.();
    winListeners.get("responsive")?.();
    expect(sent.map((item) => item.properties.kind)).toEqual([
      "renderer_unresponsive",
      "renderer_responsive",
    ]);
  });
});
