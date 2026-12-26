import { describe, expect, test } from "bun:test";
import { createRequire } from "node:module";
import { installErrorTelemetry, trackScreen } from "../../ui/src/lib/telemetry";

const require = createRequire(import.meta.url);
const { createShellTelemetry } = require("../../shell/telemetry.mjs") as {
  createShellTelemetry(options: { sendToAgent: (command: unknown) => void; packaged: boolean }): {
    env(): Record<string, string>;
    onStatus(message: { update?: { channel?: string } }): void;
    onAgentExit(code: number | null, signal: string | null): void;
    onRendererGone(reason: string): void;
    onShellError(kind: string, extra?: Record<string, unknown>): void;
    attachWindow(win: unknown): void;
    onUpdaterStatus(status: {
      state: string;
      enabled: boolean;
      message?: string;
      code?: string;
    }): void;
    onDeepLink(): void;
  };
};

describe("shell telemetry wrapper", () => {
  test("queues crashes before status and classifies updater errors without raw messages", () => {
    const sent: unknown[] = [];
    const shell = createShellTelemetry({
      sendToAgent: (command: unknown) => sent.push(command),
      packaged: true,
    });
    expect(shell.env().FLECTEN_PACKAGED).toBe("1");
    expect(Number(shell.env().FLECTEN_LAUNCH_TS)).toBeGreaterThan(0);

    shell.onAgentExit(0, null);
    shell.onAgentExit(1, null);
    shell.onRendererGone("oom");
    shell.onDeepLink();
    expect(sent).toHaveLength(0);

    shell.onStatus({ update: { channel: "stable" } });
    expect(sent).toHaveLength(3);
    expect(sent[0]).toEqual({
      type: "telemetry.track",
      event: "app.crashed",
      properties: { source: "sidecar", restart_count: 1, exit_code: 1 },
    });
    expect(sent[1]).toEqual({
      type: "telemetry.track",
      event: "app.crashed",
      properties: { source: "renderer", error_name: "oom" },
    });
    expect(sent[2]).toEqual({
      type: "telemetry.track",
      event: "app.deep_link",
      properties: { kind: "session" },
    });

    shell.onUpdaterStatus({
      state: "error",
      enabled: true,
      message: "Ed25519 signature mismatch for https://secret-internal.host/beta.yml",
      code: "ERR_UPDATER_INVALID_SIGNATURE",
    });
    expect(sent[3]).toEqual({
      type: "telemetry.track",
      event: "updater.state",
      properties: { state: "error", channel: "stable", error_kind: "signature" },
    });
  });

  test("shell attachWindow and ui telemetry attach screen/surface context on errors", () => {
    const sent: Array<{ type: string; event: string; properties: Record<string, unknown> }> = [];
    const shell = createShellTelemetry({
      sendToAgent: (command: unknown) => sent.push(command as (typeof sent)[number]),
      packaged: false,
    });
    shell.onStatus({ update: { channel: "beta" } });
    const winListeners = new Map<string, (...args: unknown[]) => void>();
    const wcListeners = new Map<string, (...args: unknown[]) => void>();
    shell.attachWindow({
      on: (ev: string, fn: (...args: unknown[]) => void) => winListeners.set(ev, fn),
      webContents: {
        on: (ev: string, fn: (...args: unknown[]) => void) => wcListeners.set(ev, fn),
      },
    });
    wcListeners.get("did-fail-load")?.({}, -105, "ERR_NAME_NOT_RESOLVED", "flecten://app", true);
    winListeners.get("unresponsive")?.();
    winListeners.get("responsive")?.();
    shell.onShellError("ipc_validation_failed");
    expect(sent.map((item) => item.properties.kind)).toEqual([
      "renderer_load_failed",
      "renderer_unresponsive",
      "renderer_responsive",
      "ipc_validation_failed",
    ]);

    const uiSent: unknown[] = [];
    const listeners = new Map<string, (event: unknown) => void>();
    const prevWindow = (globalThis as { window?: unknown }).window;
    (globalThis as { window?: unknown }).window = {
      desktop: { agent: { send: (cmd: unknown) => uiSent.push(cmd), onEvent: () => () => {} } },
      addEventListener: (ev: string, fn: (event: unknown) => void) => listeners.set(ev, fn),
      removeEventListener: (ev: string) => listeners.delete(ev),
    };
    try {
      const cleanup = installErrorTelemetry();
      trackScreen("agent", "terminal", "split", 1480);
      listeners.get("error")?.({ error: new TypeError("boom") });
      cleanup();
      expect(
        uiSent.find((item: unknown) => (item as { event?: string }).event === "ui.error"),
      ).toEqual({
        type: "telemetry.track",
        event: "ui.error",
        properties: {
          source: "window_error",
          error_name: "TypeError",
          screen: "agent",
          surface: "terminal",
          has_stack: true,
        },
      });
    } finally {
      if (prevWindow === undefined) delete (globalThis as { window?: unknown }).window;
      else (globalThis as { window?: unknown }).window = prevWindow;
    }
  });
});
