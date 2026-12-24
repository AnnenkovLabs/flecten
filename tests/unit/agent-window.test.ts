import { describe, expect, test } from "bun:test";
import { resolve } from "node:path";
import { AgentUiActionSchema, type AgentUiEvent } from "../../shared/agent-ui";
import { editorArguments, findEditor } from "../../shell/editors.mjs";
import { AgentHost, NoWindowError } from "../../src/app/agent/host";
import { viewTools } from "../../src/app/agent/view";
import { changed, SETTABLE } from "../../src/app/agent/view/settable";
import { HarnessConfigSchema } from "../../src/config/schema";
import { strictSchema } from "../../src/providers/schema";
import type { ToolContext } from "../../src/tools/types";
import { answerAgentEvent } from "../../ui/src/lib/agent-ui/connect";
import { openChat } from "../../ui/src/lib/agent-ui/navigate";
import type { AgentWindow } from "../../ui/src/lib/agent-ui/window";
import {
  clearComposerDraft,
  composerDrafts,
  composerTaskKey,
  writeComposerDraft,
} from "../../ui/src/lib/composer/drafts.svelte";

const config = HarnessConfigSchema.parse({
  context: {},
  provider: "p",
  model: "m",
  providers: {
    p: { protocol: "openai-chat", baseUrl: "http://localhost", models: { m: {}, n: {} } },
  },
});

const context = (signal = new AbortController().signal) =>
  ({ sessionId: "s", cwd: resolve("."), signal }) as ToolContext;

/** A window on the chat `s` with an unsaved Atlas page or unsaved settings. */
function fakeWindow(options: { dirtySettings?: boolean; typing?: boolean; view?: "atlas" } = {}) {
  const log: string[] = [];
  let view: "agent" | "atlas" = options.view ?? "agent";
  const win = {
    run: {
      activeTask: "s",
      sessions: [{ id: "s" }, { id: "t" }],
      ide: { tabs: [] },
      view: { subagents: { items: [] } },
    },
    workspace: { dockOpen: false, surface: "thread" },
    atlas: { doc: { dirty: true, flush: async () => false } },
    shell: {
      view: () => view,
      // The real shell refuses to leave an Atlas page it cannot save.
      show: async (next: "agent") => {
        if (view === "atlas") return false;
        view = next;
        return true;
      },
      blocked: () => null,
      phone: () => false,
      startScreen: () => false,
      sidePanel: () => null,
      setSidePanel: () => log.push("panel"),
      selectSurface: () => log.push("surface"),
    },
    settings: {
      open: options.dirtySettings ?? false,
      dirty: options.dirtySettings ?? false,
      close: () => log.push("settings closed"),
    },
    files: { current: null, close: () => log.push("viewer closed") },
    desktop: () => undefined,
    typing: () => options.typing ?? false,
    focused: () => true,
  } as unknown as AgentWindow;
  return { win, log };
}

const event = (action: AgentUiEvent["action"], sessionId = "s", sentAt = Date.now()) => ({
  type: "agent.ui",
  id: "1",
  sessionId,
  sentAt,
  action,
});

describe("window actions", () => {
  test("only listed panes and well formed actions pass", () => {
    expect(AgentUiActionSchema.safeParse({ kind: "pane.open", pane: "shell" }).success).toBe(false);
    expect(AgentUiActionSchema.safeParse({ kind: "run", command: "rm" }).success).toBe(false);
    expect(
      AgentUiActionSchema.safeParse({ kind: "pane.open", pane: "file", line: 0 }).success,
    ).toBe(false);
  });

  test("an editor with unsaved work is never discarded", async () => {
    for (const options of [{ view: "atlas" as const }, { dirtySettings: true }]) {
      for (const action of [
        { kind: "pane.open", pane: "changes" } as const,
        { kind: "pane.close" } as const,
      ]) {
        const { win, log } = fakeWindow(options);
        const result = await answerAgentEvent(win, event(action));
        expect(result?.ok).toBe(false);
        expect(log).not.toContain("settings closed");
        expect(log).not.toContain("surface");
      }
    }
  });

  test("nothing moves while the person types or reads another chat", async () => {
    const open = { kind: "pane.open", pane: "changes" } as const;
    const typing = fakeWindow({ typing: true });
    expect((await answerAgentEvent(typing.win, event(open)))?.error).toContain("typing");
    const other = fakeWindow();
    expect((await answerAgentEvent(other.win, event(open, "t")))?.error).toContain("another chat");
    expect([...typing.log, ...other.log]).toEqual([]);
  });

  test("a draft goes below their text, into its own chat, and never into another project", async () => {
    const draft = (text: string) => ({ kind: "draft", text }) as const;
    const { win } = fakeWindow();
    const [mine, other] = [composerTaskKey("s"), composerTaskKey("t")];
    writeComposerDraft("Their words", [], mine);
    try {
      expect((await answerAgentEvent(win, event(draft("Mine"))))?.ok).toBe(true);
      expect(composerDrafts.values[mine]).toBe("Their words\n\nMine");
      expect((await answerAgentEvent(win, event(draft("Next"), "t")))?.ok).toBe(true);
      expect(composerDrafts.values[other]).toBe("Next");
      expect(await answerAgentEvent(win, event(draft("Lost"), "elsewhere"))).toBeNull();
      const typing = fakeWindow({ typing: true });
      expect((await answerAgentEvent(typing.win, event(draft("No"))))?.error).toContain("typing");
      expect(composerDrafts.values[mine]).toBe("Their words\n\nMine");
    } finally {
      clearComposerDraft(mine);
      clearComposerDraft(other);
    }
  });

  test("a replayed action is left alone, and a window without a desktop stays silent", async () => {
    const { win, log } = fakeWindow();
    const old = event({ kind: "pane.open", pane: "changes" }, "s", Date.now() - 120_000);
    expect(await answerAgentEvent(win, old)).toBeNull();
    expect(await answerAgentEvent(win, event({ kind: "reveal", path: "/x" }))).toBeNull();
    expect(log).toEqual([]);
  });
});

test("split opens any other chat of the project as a tab beside the conversation", async () => {
  const { win, log } = fakeWindow();
  Object.assign(win.run, { sessions: [{ id: "other" }], refreshSessions: async () => {} });
  Object.assign(win.shell, { canSplit: () => true });
  Object.assign(win.workspace, {
    setLayout: (layout: string) => log.push(layout),
    openInDock: (tab: string) => log.push(tab),
    dockTabs: [],
  });
  Object.assign(win.run, { view: { subagents: { items: [] } }, info: null });
  const open = (sessionId: string) =>
    openChat(win, sessionId, "split").then(
      () => "",
      (error: Error) => error.message,
    );
  expect(await open("other")).toBe("");
  expect(log).toContain("split");
  expect(log).toContain("chat:other");
  expect(await open("s")).toContain("conversation itself");
  expect(await open("gone")).toContain("no chat");
});

describe("AgentHost.ui", () => {
  test("the first answer wins", async () => {
    const host = new AgentHost();
    host.attach({
      command: async () => ({}),
      broadcast: ({ id }) =>
        queueMicrotask(() => {
          host.answer({ id, ok: true, data: { from: "first" } });
          host.answer({ id, ok: false, error: "second" });
        }),
    });
    expect(await host.ui("s", { kind: "layout" }, context().signal)).toEqual({ from: "first" });
  });

  test("gives up when no window answers", async () => {
    const host = new AgentHost();
    host.attach({ command: async () => ({}), broadcast: () => {} });
    const timeout = AbortSignal.timeout;
    AbortSignal.timeout = () => timeout.call(AbortSignal, 5);
    try {
      await expect(host.ui("s", { kind: "layout" }, context().signal)).rejects.toBeInstanceOf(
        NoWindowError,
      );
    } finally {
      AbortSignal.timeout = timeout;
    }
  });
});

describe("settings an agent may change", () => {
  const host = new AgentHost();
  const saved: unknown[] = [];
  let live = config;
  host.attach({
    command: async (type, args) => {
      if (type === "settings.save") {
        saved.push(args);
        live = args.config as typeof config;
      }
      return { settings: { config: live } };
    },
    broadcast: () => {},
  });
  const tools = viewTools(host);
  const named = (name: string) => {
    const tool = tools.find((candidate) => candidate.name === name);
    if (!tool) throw new Error(`no tool ${name}`);
    return tool;
  };
  const change = named("settings_change");

  test("every forbidden area is refused before anything is saved", async () => {
    const forbidden = [
      "access",
      "accessMode",
      "permissions",
      "permissions.default",
      "sandbox.enabled",
      "sandboxes",
      "trust",
      "hooks",
      "mcp.servers",
      "modules",
      "skills.trust",
      "providers",
      "providers.p.apiKey",
      "providers.p.baseUrl",
      "terminal.shell",
      "voice.local.model",
      "update.feedUrl",
      "__proto__.x",
    ];
    for (const setting of forbidden) {
      const args = { setting, currentValue: "default", value: "true" };
      expect(change.schema.safeParse(args).success).toBe(false);
      await expect(change.execute(args, context())).rejects.toThrow("cannot be set here");
      expect(() => changed(config, setting, { value: "true" })).toThrow("cannot be set here");
    }
    expect(saved).toEqual([]);
    for (const { path } of SETTABLE.values())
      expect([
        "permissions",
        "sandbox",
        "sandboxes",
        "hooks",
        "mcp",
        "modules",
        "providers",
      ]).not.toContain(path[0]);
  });

  test("one setting changes and the rest of the config stays", async () => {
    const args = { setting: "conversation.worker", currentValue: "default", provider: "p" };
    await change.execute({ ...args, model: "n" }, context());
    const next = live;
    expect(next.conversation?.worker).toEqual({ provider: "p", model: "n" });
    expect(next.providers).toEqual(config.providers);
    expect(change.risk?.({ ...args, model: "n" })?.detail).toBe(
      "conversation.worker: from default to p/n",
    );
  });

  test("a number sent as a number is the same as its text", async () => {
    const args = change.schema.parse({
      setting: "checkpoints.keep",
      currentValue: "500",
      value: 50,
    });
    expect(change.risk?.(args)?.detail).toBe("checkpoints.keep: from 500 to 50");
    expect(changed(config, "checkpoints.keep", { value: "50" }).checkpoints?.keep).toBe(50);
    await change.execute(args, context());
    expect(live.checkpoints?.keep).toBe(50);
  });

  test("a wrong old value or an impossible new one saves nothing", async () => {
    const before = saved.length;
    await expect(
      change.execute({ setting: "ui.sendShortcut", currentValue: "x", value: "enter" }, context()),
    ).rejects.toThrow("is enter, not x");
    expect(() => changed(config, "sessions.maxConcurrent", { value: "99" })).toThrow("1 to 16");
    expect(() => changed(config, "model", { provider: "p", model: "gone" })).toThrow("unknown");
    expect(saved.length).toBe(before);
  });

  test("tool parameters pass the strict schema check", () => {
    for (const tool of tools) {
      expect(strictSchema(tool.parameters).strict).toBe(true);
      expect(JSON.stringify(tool.parameters)).not.toContain('"format":');
    }
  });

  test("a notification is one short line, and reveal stays in the project", async () => {
    const notify = named("notify_user");
    expect(notify.schema.safeParse({ message: "a\nb" }).success).toBe(false);
    expect(notify.schema.safeParse({ message: "a".repeat(200) }).success).toBe(false);
    const reveal = named("show_in_file_manager");
    await expect(reveal.execute({ path: "../x" }, context())).rejects.toThrow("outside");
  });
});

test("an editor is found by path and started with separate arguments", () => {
  const editor = findEditor({
    platform: "linux",
    env: { PATH: "/usr/bin" },
    exists: (file: string) => file === "/usr/bin/zeditor",
  });
  if (!editor) throw new Error("no editor");
  expect(editor.name).toBe("Zed");
  expect(editorArguments(editor, "/a b;c", 3)).toEqual(["/a b;c:3"]);
  expect(
    findEditor({ platform: "linux", env: { PATH: "/usr/bin" }, exists: () => false }),
  ).toBeNull();
});
