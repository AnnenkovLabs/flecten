import { afterEach, describe, expect, test } from "bun:test";
import { CanvasModel } from "../../ui/src/lib/atlas/canvas.svelte";
import { DocumentBuffer } from "../../ui/src/lib/atlas/document.svelte";
import { AtlasStore } from "../../ui/src/lib/atlas/store.svelte";
import { applyCardPatch, changedFields } from "../../ui/src/lib/kanban/operations";
import { type KanbanHost, KanbanStore } from "../../ui/src/lib/kanban/store.svelte";
import type { RunStore } from "../../ui/src/lib/run.svelte";
import type { AgentCommand, AgentEvent } from "../../ui/src/lib/types";

const originalWindow = globalThis.window;
afterEach(() => {
  globalThis.window = originalWindow;
});

/** A core that answers each command with `answer`, or refuses it with the code it throws. */
function core(answer: (command: AgentCommand) => object) {
  let listener: (event: AgentEvent) => void = () => {};
  globalThis.window = {
    desktop: {
      agent: {
        onEvent: (next: (event: AgentEvent) => void) => {
          listener = next;
          return () => {};
        },
        send: (command: AgentCommand & { requestId: string }) => {
          let reply: object;
          try {
            reply = { ok: true, ...answer(command) };
          } catch (code) {
            reply = { ok: false, error: String(code), code };
          }
          queueMicrotask(() =>
            listener({
              type: "response",
              requestId: command.requestId,
              ...reply,
            } as unknown as AgentEvent),
          );
        },
      },
    },
  } as unknown as Window & typeof globalThis;
}

test("a tree asked for twice at once is there for both who asked", async () => {
  core((command) =>
    command.type === "atlas.tree"
      ? { space: command.space, root: "/p", exists: true, entries: [] }
      : {},
  );
  const run = { info: { projectRoot: "/p", cwd: "/p" }, projects: [] } as unknown as RunStore;
  const atlas = new AtlasStore(run, () => {});
  const seen: string[][] = [];
  const first = atlas.load().then(() => seen.push(Object.keys(atlas.trees).sort()));
  const second = atlas.load().then(() => seen.push(Object.keys(atlas.trees).sort()));
  await Promise.all([first, second]);
  expect(seen).toEqual([
    ["personal", "project"],
    ["personal", "project"],
  ]);
});

describe("nothing typed or drawn is lost", () => {
  test("text of a page that was moved away goes to a new file, and the page can be left", async () => {
    const written: string[] = [];
    core((command) => {
      if (command.type === "atlas.proposals.list") return { proposals: [] };
      if (command.type === "atlas.read") throw "not_found";
      if (command.type !== "atlas.write") return {};
      if (command.expectedRevision !== null) throw "conflict";
      written.push(`${command.path}: ${command.text}`);
      return { revision: "b" };
    });
    const doc = new DocumentBuffer(
      {
        space: "project",
        path: "Auth.md",
        text: "Old",
        revision: "a",
        backlinks: [],
        outdated: [],
        proposals: 0,
      },
      "Auth",
      () => {},
    );
    doc.edit("Typed meanwhile");
    expect(await doc.flush()).toBe(true);
    expect(written).toEqual(["Auth unsaved.md: Typed meanwhile"]);
    expect(doc.location.path).toBe("Auth unsaved.md");
    doc.dispose();
  });

  test("a canvas takes a deletion back and forth, but not over someone else's change", () => {
    const node = { id: "n", type: "text", text: "Keep", x: 0, y: 0, width: 100, height: 60 };
    const doc = {
      text: JSON.stringify({ nodes: [node], edges: [], author: "user" }),
      edit(text: string) {
        this.text = text;
      },
    };
    const host = { clientWidth: 800, clientHeight: 600 } as HTMLElement;
    const model = new CanvasModel(doc as unknown as DocumentBuffer, host, () => {});
    model.selected = ["n"];
    model.remove();
    model.step();
    expect(JSON.parse(doc.text)).toMatchObject({ nodes: [{ text: "Keep" }], author: "user" });
    model.step(true);
    expect(JSON.parse(doc.text).nodes).toEqual([]);
    model.load(JSON.stringify({ nodes: [{ ...node, text: "Agent's" }], edges: [] }));
    model.step();
    expect(model.data.nodes.map((n) => n.type === "text" && n.text)).toEqual(["Agent's"]);
  });

  test("a task window saves only what was changed in it", () => {
    const opened = { columnId: "todo", title: "Ship", description: "" };
    const card = { ...opened, columnId: "review" } as Parameters<typeof applyCardPatch>[0];
    const patch = changedFields(opened, { ...opened, title: "Ship it" });
    expect(patch).toEqual({ title: "Ship it" });
    expect(applyCardPatch(card, patch)).toMatchObject({ columnId: "review", title: "Ship it" });
  });

  test("a second press on a task does not start a second chat", async () => {
    let started = 0;
    const gate = Promise.withResolvers<string>();
    const store = new KanbanStore({
      currentCwd: () => null,
      isProjectless: () => true,
      projects: () => [],
      isIdeDirty: () => false,
      startChat: () => {
        started += 1;
        return gate.promise;
      },
      openSession: async () => {},
    } satisfies KanbanHost);
    const board = store.boards[0];
    if (!board) throw new Error("no board");
    const column = board.columns[0]?.id ?? "";
    const card = store.createCard(board.id, { columnId: column, title: "Ship" });
    if (!card) throw new Error("no card");
    const first = store.openInChat(board.id, card.id);
    expect(await store.openInChat(board.id, card.id)).toBe(false);
    expect(await store.openInChat(board.id, card.id)).toBe(false);
    gate.resolve("sess");
    expect(await first).toBe(true);
    expect(started).toBe(1);
  });
});
