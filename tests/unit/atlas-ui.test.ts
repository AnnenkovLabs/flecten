import { afterEach, describe, expect, test } from "bun:test";
import { DocumentBuffer } from "../../ui/src/lib/atlas/document.svelte";
import { type PageLink, resolvePage } from "../../ui/src/lib/atlas/links";
import { buildTree, safeName } from "../../ui/src/lib/atlas/tree";
import { conversation } from "../../ui/src/lib/lines/chat";
import type { AgentCommand, AgentEvent, ThreadItem } from "../../ui/src/lib/types";

const originalWindow = globalThis.window;
afterEach(() => {
  globalThis.window = originalWindow;
});

const page = (path: string, title: string): PageLink => ({
  path,
  title,
  kind: "page",
  space: "project",
});

describe("atlas in the UI", () => {
  test("a link takes the first page matching by path, path without .md, or title", () => {
    const pages = [
      page("a.md", "Notes"),
      page("notes.md", "Other"),
      page("b.md", "B.MD"),
      page("c", "a"),
    ];
    expect(resolvePage(pages, "notes")?.path).toBe("a.md");
    expect(resolvePage(pages, "Notes.md")?.path).toBe("notes.md");
    expect(resolvePage(pages, "A")?.path).toBe("a.md");
    expect(resolvePage(pages, "b.md")?.path).toBe("b.md");
    expect(resolvePage(pages, "missing")).toBeUndefined();
    expect(resolvePage([page("new.md", "Notes")], "notes")?.path).toBe("new.md");
  });

  test("the tree merges a page with its folder, keeps boards at the root and sorts by title", () => {
    const entry = (path: string, title: string, kind: "page" | "folder" | "board" = "page") => ({
      path,
      title,
      kind,
    });
    const tree = buildTree(
      [
        entry("Plan 10.md", "Plan 10"),
        entry("Plan 2.md", "Plan 2"),
        entry("Guide", "Guide", "folder"),
        entry("Guide.md", "Guide"),
        entry("Guide/Start.md", "Start"),
        entry("Loose", "Loose", "folder"),
        entry("Loose/Inner.md", "Inner"),
        entry("boards", "boards", "folder"),
        entry("boards/todo", "Todo", "board"),
      ],
      "en",
    );
    expect(tree.map((node) => node.title)).toEqual(["Guide", "Loose", "Plan 2", "Plan 10", "Todo"]);
    expect(tree[0]).toMatchObject({ kind: "page", path: "Guide.md" });
    expect(tree[0]?.children.map((node) => node.title)).toEqual(["Start"]);
    expect(tree[1]).toMatchObject({ kind: "folder" });
    expect(tree[1]?.children.map((node) => node.title)).toEqual(["Inner"]);
  });

  test("a title becomes a file name by dropping what a file cannot hold", () => {
    expect(safeName("  Q3: plan / draft?  ")).toBe("Q3 plan draft");
    expect(safeName(".hidden.")).toBe("hidden");
    expect(safeName("con")).toBe("con page");
    expect(safeName("///")).toBe("Untitled");
  });

  test("another page's change refreshes backlinks and keeps the open text", async () => {
    let listener: (event: AgentEvent) => void = () => {};
    let reads = 0;
    const backlinks = [{ path: "from.md", title: "From" }];
    const disk = {
      space: "project" as const,
      path: "open.md",
      text: "mine",
      revision: "1",
      backlinks: [],
      outdated: [],
      proposals: 0,
    };
    globalThis.window = {
      desktop: {
        agent: {
          onEvent: (next: (event: AgentEvent) => void) => {
            listener = next;
            return () => {};
          },
          send: (command: AgentCommand & { requestId: string }) => {
            const data =
              command.type === "atlas.read"
                ? { ...disk, text: "theirs", revision: `${++reads + 1}`, backlinks }
                : { proposals: [] };
            queueMicrotask(() =>
              listener({
                type: "response",
                requestId: command.requestId,
                ok: true,
                ...data,
              } as unknown as AgentEvent),
            );
          },
        },
      },
    } as unknown as Window & typeof globalThis;
    const doc = new DocumentBuffer(disk, "Open", () => {});
    doc.touched();
    doc.touched();
    expect(reads).toBe(0);
    await Bun.sleep(1100);
    expect(reads).toBe(1);
    expect(doc.text).toBe("mine");
    expect(doc.disk.revision).toBe("1");
    expect(doc.disk.backlinks).toEqual(backlinks);
    expect(doc.theirs).toBeUndefined();
    doc.dispose();
  });

  test("a reply card is parsed once and again only when its call changes", () => {
    const action = {
      id: "say-1",
      tool: "say",
      state: "succeeded",
      detail: { input: { text: "Hi" }, resultData: { delivered: true, proactive: false } },
    };
    const items = [
      { kind: "run", id: "run", summary: { startedAt: 1, list: [action] } },
    ] as unknown as ThreadItem[];
    const line = { tasks: [], watches: [], proposals: [] } as never;
    const first = conversation(items, line)[0];
    const again = conversation(items, line)[0];
    if (first?.kind !== "answer" || again?.kind !== "answer") throw new Error("no reply card");
    expect(first.text).toBe("Hi");
    expect(again.lineCard).toBe(first.lineCard);
    action.detail = { ...action.detail, input: { text: "Bye" } };
    expect(conversation(items, line)[0]).toMatchObject({ text: "Bye" });
  });
});
