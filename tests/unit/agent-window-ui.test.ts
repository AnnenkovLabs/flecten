import { describe, expect, test } from "bun:test";
import { AgentUiActionSchema, type AgentUiEvent } from "../../shared/agent-ui";
import { editorArguments, findEditor } from "../../shell/editors.mjs";
import { answerAgentEvent } from "../../ui/src/lib/agent-ui/connect";
import { openChat } from "../../ui/src/lib/agent-ui/navigate";
import type { AgentWindow } from "../../ui/src/lib/agent-ui/window";
import {
  clearComposerDraft,
  composerDrafts,
  composerTaskKey,
  writeComposerDraft,
} from "../../ui/src/lib/composer/drafts.svelte";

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
