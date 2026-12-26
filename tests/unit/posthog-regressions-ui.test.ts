import { afterEach, describe, expect, test } from "bun:test";
import { createRequire } from "node:module";
import { RunStore } from "../../ui/src/lib/run.svelte";
import type { AgentCommand, AgentEvent, AgentInfo } from "../../ui/src/lib/types";

const require = createRequire(import.meta.url);
const { createShellTelemetry } = require("../../shell/telemetry.mjs") as {
  createShellTelemetry(options: { sendToAgent: (command: unknown) => void; packaged: boolean }): {
    onStatus(message: { update?: { channel?: string } }): void;
    onRendererGone(reason: string, exitCode?: number): void;
  };
};

const originalWindow = globalThis.window;

afterEach(() => {
  globalThis.window = originalWindow;
});

describe("PostHog telemetry and runtime bug regressions", () => {
  test("ignores clean-exit renderer teardown while still reporting real crashes", () => {
    const sent: Array<{ event: string; properties: Record<string, unknown> }> = [];
    const shell = createShellTelemetry({
      sendToAgent: (cmd) => sent.push(cmd as (typeof sent)[number]),
      packaged: false,
    });
    shell.onStatus({ update: { channel: "stable" } });
    shell.onRendererGone("clean-exit", 0);
    expect(sent).toHaveLength(0);
    shell.onRendererGone("crashed", 139);
    expect(sent).toHaveLength(1);
    expect(sent[0]).toMatchObject({
      event: "app.crashed",
      properties: { source: "renderer", error_name: "crashed", exit_code: 139 },
    });
  });

  test("a model without reasoning drops the chosen level", async () => {
    const info: AgentInfo = {
      cwd: "/p",
      project: "P",
      branch: "main",
      user: "U",
      provider: "relay",
      model: "reasoner",
      contextWindow: 128000,
      maxOutputTokens: 4096,
      providers: [
        {
          id: "relay",
          name: "Relay",
          protocol: "openai-chat",
          baseUrl: "http://localhost",
          apiKeySet: true,
          active: true,
          models: {
            reasoner: { reasoning: true, reasoningLevels: ["low", "high", "max"] },
            plain: { reasoning: false },
          },
        },
      ],
    };
    const listeners = new Set<(event: AgentEvent) => void>();
    globalThis.window = Object.assign(new EventTarget(), {
      desktop: {
        agent: {
          onEvent(fn: (ev: AgentEvent) => void) {
            listeners.add(fn);
            return () => listeners.delete(fn);
          },
          send(cmd: AgentCommand) {
            queueMicrotask(() => {
              if (cmd.type === "model.set") {
                const nextInfo: AgentInfo = {
                  ...info,
                  provider: cmd.provider,
                  model: cmd.model,
                  ...(cmd.sessionId ? { sessionId: cmd.sessionId } : {}),
                  ...(cmd.reasoning ? { reasoning: cmd.reasoning } : {}),
                };
                for (const fn of listeners)
                  fn({ type: "response", requestId: cmd.requestId, ok: true, info: nextInfo });
              }
            });
          },
        },
      },
    }) as unknown as Window & typeof globalThis;
    const store = new RunStore();
    store.handle({ type: "status", ...info });
    store.setReasoning("max");
    await store.modelChange;
    await store.setModel("relay", "plain");
    expect(store.reasoning).toBe("auto");
  });
});
