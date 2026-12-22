import { afterEach, describe, expect, test } from "bun:test";
import { mkdtemp, rm } from "node:fs/promises";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { join } from "node:path";
import {
  CommandRepeatTracker,
  HARD_FAILURE_REPEAT_LIMIT,
} from "../../src/core/loop/command-repeat";
import { runLoop } from "../../src/core/loop/loop";
import type { LoopEvent } from "../../src/core/loop/types";
import type { Message } from "../../src/core/types";
import { marketplaceJson } from "../../src/modules/marketplace-download";
import type { ModelEvent, ModelProvider } from "../../src/providers/types";
import { builtinTools } from "../../src/tools/builtin";
import { ToolRegistry } from "../../src/tools/registry";
import { ReadTracker } from "../../src/tools/util/read-tracker";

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

const dirs: string[] = [];
const originalFetch = globalThis.fetch;

afterEach(async () => {
  globalThis.fetch = originalFetch;
  await Promise.all(dirs.splice(0).map((dir) => rm(dir, { recursive: true, force: true })));
});

async function tempDir(): Promise<string> {
  const dir = await mkdtemp(join(tmpdir(), "flecten-posthog-027-"));
  dirs.push(dir);
  return dir;
}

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

  test("CommandRepeatTracker aborts and runLoop exits cleanly on infinite identical tool failures with maxTurns 0", async () => {
    const tracker = new CommandRepeatTracker();
    let hit: ReturnType<CommandRepeatTracker["observe"]>;
    for (let i = 0; i < HARD_FAILURE_REPEAT_LIMIT; i += 1) {
      hit = tracker.observe(
        { id: `c${i}`, name: "read", args: { path: "missing.ts" } },
        { ok: false, output: "", error: "invalid_args" },
      );
    }
    expect(hit?.abort).toBe(true);
    expect(hit?.count).toBe(HARD_FAILURE_REPEAT_LIMIT);

    const cwd = await tempDir();
    let calls = 0;
    const provider: ModelProvider = {
      id: "stub",
      model: "m1",
      async *stream(): AsyncIterable<ModelEvent> {
        calls += 1;
        yield {
          type: "tool_call",
          id: `call-${calls}`,
          name: "read",
          args: { path: "missing.ts" },
        };
        yield { type: "done", reason: "tool_use" };
      },
    };
    const limits = {
      maxOutputBytes: 50_000,
      maxOutputLines: 2000,
      bashTimeoutMs: 10_000,
      readLimitLines: 2000,
    };
    const events: LoopEvent[] = [];
    const messages: Message[] = [];
    const result = await runLoop("keep calling broken tool", {
      provider,
      tools: new ToolRegistry(builtinTools(), { limits }),
      system: "sys",
      messages,
      signal: new AbortController().signal,
      emit: (event) => events.push(event),
      maxTurns: 0,
      maxTokens: 1000,
      contextWindow: 50_000,
      reserveTokens: 1000,
      continuations: 0,
      parallelTools: false,
      toolContext: {
        sessionId: "s-loop",
        cwd,
        logDir: join(cwd, "logs"),
        limits,
        reads: new ReadTracker(),
      },
    });

    expect(result.stopReason).toBe("end");
    expect(result.turns).toBe(HARD_FAILURE_REPEAT_LIMIT);
    expect(events.some((e) => e.type === "turn.finished" && e.reason === "tool_error_loop")).toBe(
      true,
    );
  });

  test("marketplaceJson reports a clear error instead of SyntaxError on non-JSON responses", async () => {
    globalThis.fetch = (async () =>
      new Response("<html>502 Bad Gateway</html>", {
        status: 200,
        headers: { "content-type": "text/html" },
      })) as unknown as typeof fetch;

    await expect(
      marketplaceJson("https://catalog.example.test/index.json", 1024 * 1024),
    ).rejects.toThrow("Catalog response is not valid JSON. Check the catalog URL.");
  });
});
