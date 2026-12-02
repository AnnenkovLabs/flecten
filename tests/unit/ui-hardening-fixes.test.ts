import { afterEach, describe, expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import "../helpers/svelte-runes";

const { MAX_PROMPT_CHARS, sendAgent } = await import("../../ui/src/lib/desktop");
const { clearMarkdownBlockCache, renderMarkdownBlocks } = await import(
  "../../ui/src/lib/markdown/render"
);
const { TaskView } = await import("../../ui/src/lib/run/view.svelte");
const { RunStore } = await import("../../ui/src/lib/run.svelte");
const { IdeWorkspace } = await import("../../ui/src/lib/ide.svelte");
const { toast } = await import("../../ui/src/lib/toast.svelte");
const { ThreadViewport } = await import("../../ui/src/lib/thread-viewport.svelte");

function uiSource(relative: string): string {
  return readFileSync(new URL(`../../ui/src/${relative}`, import.meta.url), "utf8");
}

const originalWindow = globalThis.window;
const originalRaf = globalThis.requestAnimationFrame;
const originalCancelRaf = globalThis.cancelAnimationFrame;

afterEach(() => {
  globalThis.window = originalWindow;
  globalThis.requestAnimationFrame = originalRaf;
  globalThis.cancelAnimationFrame = originalCancelRaf;
  toast.dispose();
  clearMarkdownBlockCache();
});

describe("E1 RAF delta batching and markdown block caching", () => {
  test("TaskView coalesces burst deltas into a single RAF flush and flushes synchronously on terminal events", () => {
    const frames = new Map<number, FrameRequestCallback>();
    let nextFrame = 1;
    globalThis.requestAnimationFrame = ((cb: FrameRequestCallback) => {
      const id = nextFrame++;
      frames.set(id, cb);
      return id;
    }) as typeof requestAnimationFrame;
    globalThis.cancelAnimationFrame = ((id: number) => {
      frames.delete(id);
    }) as typeof cancelAnimationFrame;

    const view = new TaskView({ checkpointSaved() {} });
    view.apply({
      type: "session.started",
      sessionId: "s1",
      provider: "p",
      model: "m",
      prompt: "hi",
      timestamp: 1000,
    });
    view.apply({ type: "message.delta", sessionId: "s1", text: "A", timestamp: 1001 });
    // Leading-edge applies first token immediately.
    expect(view.thread.items.at(-1)).toMatchObject({ kind: "answer", text: "A" });
    expect(frames.size).toBe(1);

    // Subsequent deltas within the same frame buffer without mutating the thread.
    view.apply({ type: "message.delta", sessionId: "s1", text: "B", timestamp: 1002 });
    view.apply({ type: "message.delta", sessionId: "s1", text: "C", timestamp: 1003 });
    expect(view.thread.items.at(-1)).toMatchObject({ kind: "answer", text: "A" });

    // Firing the RAF callback flushes buffered deltas in one batch.
    for (const [id, cb] of [...frames.entries()]) {
      frames.delete(id);
      cb(16);
    }
    expect(view.thread.items.at(-1)).toMatchObject({ kind: "answer", text: "ABC" });

    // Terminal event flushes pending deltas synchronously before settling.
    view.apply({ type: "message.delta", sessionId: "s1", text: "D", timestamp: 1004 });
    view.apply({
      type: "message.finished",
      sessionId: "s1",
      text: "ABCD",
      reasoning: "",
      toolCalls: [],
      timestamp: 1005,
    });
    expect(view.thread.items.at(-1)).toMatchObject({
      kind: "answer",
      text: "ABCD",
      streaming: false,
    });
    expect(frames.size).toBe(0);
  });

  test("renderMarkdownBlocks caches settled blocks during streaming and preserves reference links", () => {
    const settled = "# Heading\n\nParagraph with [ref][docs].\n\n";
    const refDef = "\n\n[docs]: https://example.com/docs";
    const first = renderMarkdownBlocks(`${settled}Growing line 1${refDef}`, true);
    const second = renderMarkdownBlocks(`${settled}Growing line 123${refDef}`, true);
    expect(first[0]).toBe(second[0]);
    expect(first[1]).toBe(second[1]);
    expect(second[1]).toContain('href="https://example.com/docs"');
    expect(second[2]).toContain("Growing line 123");
  });

  test("ReasoningBlock defers Markdown rendering while collapsed and RunGroup freezes collapsed timeline", () => {
    const reasoning = uiSource("components/ReasoningBlock.svelte");
    expect(reasoning).toContain("{#if expanded}");
    expect(reasoning).toContain("<Markdown {text} {streaming} />");
    const runGroup = uiSource("components/RunGroup.svelte");
    expect(runGroup).toContain("if (!expanded) return cachedTimeline;");
  });
});

describe("E2 TwinBlob RAF lifecycle and WebGL2 context release", () => {
  test("TwinBlob tracks destroyed, pauses offscreen/hidden, and never duplicates RAF in measure()", () => {
    const source = uiSource("components/twin/TwinBlob.svelte");
    expect(source).toContain("let destroyed = false;");
    expect(source).toContain("IntersectionObserver");
    expect(source).toContain("visibilitychange");
    expect(source).toContain("renderer = null;");
    expect(source).toContain("if (raf === 0) raf = requestAnimationFrame(tick);");
  });

  test("blob-renderer and renderer release WEBGL_lose_context on dispose()", () => {
    for (const file of ["lib/twin/blob-renderer.ts", "lib/twin/renderer.ts"]) {
      const source = uiSource(file);
      expect(source).toContain('gl.getExtension?.("WEBGL_lose_context")?.loseContext()');
    }
  });
});

describe("E3 prompt length guard & E8 Escape modal guard", () => {
  test("sendAgent returns false when prompt exceeds MAX_PROMPT_CHARS or bridge rejects", () => {
    let sentCount = 0;
    let bridgeResult: boolean | undefined = true;
    globalThis.window = {
      desktop: {
        agent: {
          send: () => {
            sentCount += 1;
            return bridgeResult;
          },
          onEvent: () => () => {},
        },
      },
    } as unknown as Window & typeof globalThis;

    expect(
      sendAgent({ type: "run", sessionId: "s1", prompt: "x".repeat(MAX_PROMPT_CHARS + 1) }),
    ).toBe(false);
    expect(sentCount).toBe(0);

    bridgeResult = false;
    expect(sendAgent({ type: "run", sessionId: "s1", prompt: "hello" })).toBe(false);
    expect(sentCount).toBe(1);
  });

  test("RunStore.start rejects oversized prompts without setting view.live or pendingSend", () => {
    globalThis.window = {
      desktop: {
        agent: {
          send: () => true,
          onEvent: () => () => {},
        },
      },
    } as unknown as Window & typeof globalThis;

    const store = new RunStore();
    const ok = store.start("x".repeat(MAX_PROMPT_CHARS + 1));
    expect(ok).toBe(false);
    expect(store.view.live).toBe(false);
    expect(store.view.pendingSend).toBe(false);
    expect(store.view.thread.items).toHaveLength(0);
    expect(toast.items.length).toBeGreaterThan(0);
  });

  test("Composer onVoiceEscape respects open dialogs and popovers", () => {
    const composer = uiSource("components/Composer.svelte");
    expect(composer).toContain('document.querySelector("dialog[open], :popover-open")');
    expect(composer).toContain("Clipboard image format is not supported.");
  });
});

describe("E5 subagent run.interrupted recovery", () => {
  test("run.interrupted marks still-running subagents as interrupted and updates thread actions", () => {
    const view = new TaskView({ checkpointSaved() {} });
    view.apply({
      type: "session.started",
      sessionId: "p1",
      provider: "p",
      model: "m",
      prompt: "run",
    });
    view.apply({
      type: "tool.started",
      sessionId: "p1",
      call: { id: "call-1", name: "task", args: { agent: "explore", prompt: "scan" } },
    });
    view.apply({
      type: "subagent.started",
      sessionId: "p1",
      subagent: {
        id: "sa-1",
        callId: "call-1",
        name: "Milo",
        avatar: 0,
        agent: "explore",
        prompt: "scan",
      },
    });
    expect(view.subagents.items[0]?.status).toBe("running");

    view.apply({ type: "run.interrupted", sessionId: "p1", at: 2000, reason: "restarted" });
    expect(view.subagents.items[0]?.status).toBe("interrupted");
    const run = view.thread.items.find((item) => item.kind === "run");
    expect(run?.kind === "run" && run.summary.list[0]?.state).toBe("interrupted");
    expect(run?.kind === "run" && run.summary.list[0]?.running).toBe(false);
  });
});

describe("E10 IME guards, modal focus, ThreadViewport.row update, and IDE refresh filter", () => {
  test("all 10 interactive components guard Enter/keydown against IME composition", () => {
    const files = [
      "components/QuestionDock.svelte",
      "components/ide/QuickOpen.svelte",
      "components/ModelPicker.svelte",
      "components/SettingsModal.svelte",
      "components/composer/ImageEditorModal.svelte",
      "components/composer/ContextMeter.svelte",
      "components/controls/Combobox.svelte",
      "components/terminal/TerminalOverlays.svelte",
      "components/terminal/TerminalTabsRail.svelte",
      "components/ModelAddForm.svelte",
    ];
    for (const file of files) {
      expect(uiSource(file)).toContain("event.isComposing || event.keyCode === 229");
    }
  });

  test("modal.ts restores focus promptly during outro and falls back to underlying dialog[open]", () => {
    const modalSource = uiSource("lib/modal.ts");
    const presenceSource = uiSource("lib/overlay-presence.ts");
    expect(modalSource).toContain("dialog[open]");
    expect(modalSource).toContain("notifyModalClosing");
    expect(presenceSource).toContain("notifyModalClosing(node)");
  });

  test("ThreadViewport.row supports update(nextId) for remapping shifted ordinal row keys", () => {
    globalThis.requestAnimationFrame = (() => 1) as typeof requestAnimationFrame;
    const viewport = new ThreadViewport();
    const element = {
      isConnected: true,
      getBoundingClientRect: () => ({ height: 80, top: 0, bottom: 80 }),
    } as unknown as HTMLElement;
    const action = viewport.row(element, "row-0");
    expect(typeof action.update).toBe("function");
    action.update("row-1");
    action.destroy();
  });

  test("IdeWorkspace skips requestRefresh for read-only tools and refreshes for mutating tools", () => {
    let refreshes = 0;
    const ide = new IdeWorkspace();
    ide.files = ["src/index.ts"];
    ide.requestRefresh = () => {
      refreshes += 1;
      return Promise.resolve();
    };

    for (const name of [
      "read",
      "grep",
      "glob",
      "lsp",
      "web_search",
      "web_fetch",
      "todo",
      "memory",
      "tool_catalog",
    ]) {
      ide.handle({
        type: "tool.finished",
        sessionId: "s1",
        call: { id: `c-${name}`, name, args: {} },
        result: { ok: true, output: "" },
      });
    }
    expect(refreshes).toBe(0);

    for (const name of [
      "write",
      "edit",
      "apply_patch",
      "bash",
      "terminal",
      "task",
      "mcp_git_commit",
    ]) {
      ide.handle({
        type: "tool.finished",
        sessionId: "s1",
        call: { id: `c-${name}`, name, args: {} },
        result: { ok: true, output: "" },
      });
    }
    expect(refreshes).toBe(7);
  });
});
