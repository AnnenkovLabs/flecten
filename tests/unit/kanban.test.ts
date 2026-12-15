import { afterEach, beforeEach, describe, expect, test } from "bun:test";
import {
  cardPhysicsStyle,
  createCardPhysics,
  resolveDropSlot,
  stepCardPhysics,
} from "../../ui/src/lib/kanban/card-physics";
import {
  type KanbanHost,
  KanbanStore,
  type StartChatPayload,
} from "../../ui/src/lib/kanban/store.svelte";
import {
  boardProjects,
  KANBAN_STORAGE_KEY,
  projectLabelForPath,
  readKanbanState,
} from "../../ui/src/lib/kanban/types";
import type { Project } from "../../ui/src/lib/types";

function createMemoryStorage(): Storage {
  const map = new Map<string, string>();
  return {
    get length() {
      return map.size;
    },
    clear() {
      map.clear();
    },
    getItem(key: string) {
      return map.get(key) ?? null;
    },
    key(index: number) {
      return [...map.keys()][index] ?? null;
    },
    removeItem(key: string) {
      map.delete(key);
    },
    setItem(key: string, value: string) {
      map.set(key, String(value));
    },
  };
}

const PROJECTS: Project[] = [
  {
    id: "p1",
    name: "alpha",
    age: "",
    current: true,
    path: "/work/alpha",
    projectRoot: "/work/alpha",
  },
  {
    id: "p2",
    name: "beta",
    age: "",
    current: false,
    path: "/work/beta",
    projectRoot: "/work/beta",
  },
  {
    id: "p0",
    name: "Standalone",
    age: "",
    current: false,
    path: "/profile/projectless",
    projectRoot: null,
  },
];

function createFakeHost() {
  const cwd: string | null = "/work/alpha";
  let ideDirty = false;
  let seq = 0;
  const started: StartChatPayload[] = [];
  const opened: { projectPath: string | null; sessionId: string }[] = [];

  const host: KanbanHost = {
    currentCwd: () => cwd,
    isProjectless: () => cwd === null,
    projects: () => PROJECTS,
    isIdeDirty: () => ideDirty,
    startChat: async (payload) => {
      started.push(payload);
      seq += 1;
      return `sess-${seq}`;
    },
    openSession: async (projectPath, sessionId) => {
      opened.push({ projectPath, sessionId });
    },
  };

  return {
    host,
    started,
    opened,
    setIdeDirty(dirty: boolean) {
      ideDirty = dirty;
    },
  };
}

describe("kanban boards", () => {
  const originalStorage = globalThis.localStorage;

  beforeEach(() => {
    Object.defineProperty(globalThis, "localStorage", {
      value: createMemoryStorage(),
      configurable: true,
      writable: true,
    });
  });

  afterEach(() => {
    Object.defineProperty(globalThis, "localStorage", {
      value: originalStorage,
      configurable: true,
      writable: true,
    });
  });

  test("persists custom boards with scopes, moves cards, and recovers from corrupted storage", () => {
    const fake = createFakeHost();
    const store = new KanbanStore(fake.host);
    expect(store.boards.length).toBe(1);

    const single = store.createBoard({
      name: "Alpha Sprint",
      scope: { kind: "project", path: "/work/alpha" },
    });
    const multi = store.createBoard({
      name: "Cross-Repo",
      scope: { kind: "projects", paths: ["/work/alpha", "/work/beta"] },
    });

    expect(boardProjects(single, PROJECTS).map((p) => p.name)).toEqual(["alpha"]);
    expect(boardProjects(multi, PROJECTS).map((p) => p.name)).toEqual(["alpha", "beta"]);
    expect(projectLabelForPath("/work/beta/", PROJECTS)).toBe("beta");
    expect(projectLabelForPath("/custom/repo/", PROJECTS)).toBe("repo");

    const c1 = store.createCard(single.id, { columnId: "backlog", title: "Task 1" });
    const c2 = store.createCard(single.id, { columnId: "backlog", title: "Task 2" });
    if (!c1 || !c2) throw new Error("Expected cards to be created");

    store.moveCard(single.id, c2.id, "backlog", c1.id);
    const ordered = store.boards.find((b) => b.id === single.id)?.cards.map((c) => c.title);
    expect(ordered).toEqual(["Task 2", "Task 1"]);

    store.updateBoard(single.id, {
      columns: [{ id: "only", title: "Only", role: "custom" }],
    });
    const updatedBoard = store.boards.find((b) => b.id === single.id);
    expect(updatedBoard?.cards.every((c) => c.columnId === "only")).toBe(true);

    localStorage.setItem(KANBAN_STORAGE_KEY, "{broken json");
    const recovered = readKanbanState();
    expect(recovered.boards.length).toBe(1);
    expect(recovered.activeBoardId).toBe(recovered.boards[0]?.id ?? null);
  });

  test("preserves chip offsets across card title insertion, whitespace and legacy labels", async () => {
    const fake = createFakeHost();
    const store = new KanbanStore(fake.host);
    const title = "Review 🔎";
    const description = "  Compare @one.png and @two.png now";
    const card = store.createCard(store.activeBoard.id, {
      columnId: "backlog",
      title,
      description,
      mentions: ["one.png", "two.png"].map((path, index) => {
        const start = description.indexOf(`@${path}`);
        return {
          path,
          kind: "image",
          start,
          end: start + 1 + path.length,
          label: index ? "old filename.png" : "Image 1",
        };
      }),
    });
    if (!card) throw new Error("Missing card");
    expect(await store.openInChat(store.activeBoard.id, card.id)).toBe(true);
    const prompt = `${title}\n\n${description}`;
    expect(fake.started[0]).toMatchObject({
      prompt,
      attachments: ["one.png", "two.png"],
      inlineImages: [
        { path: "one.png", start: prompt.indexOf("@one.png"), label: "Image 1" },
        { path: "two.png", start: prompt.indexOf("@two.png") },
      ],
    });
    expect(fake.started[0]?.inlineImages[1]?.label).toBeUndefined();
  });

  test("opens or starts a real chat from a card and blocks cross-project switch when IDE is dirty", async () => {
    const fake = createFakeHost();
    const store = new KanbanStore(fake.host);
    const board = store.activeBoard;

    const card = store.createCard(board.id, {
      columnId: "backlog",
      title: "Build auth",
      description: "Use OAuth PKCE in @src/auth.ts",
      mentions: [{ start: 18, end: 30, path: "src/auth.ts", kind: "file" }],
      attachments: ["docs/spec.pdf"],
      provider: "anthropic",
      model: "claude-sonnet-4-5",
      reasoning: "high",
      projectPath: "/work/alpha",
    });
    if (!card) throw new Error("Expected card to be created");

    expect(await store.openInChat(board.id, card.id)).toBe(true);
    expect(fake.started).toEqual([
      {
        projectPath: "/work/alpha",
        prompt: "Build auth\n\nUse OAuth PKCE in @src/auth.ts",
        attachments: ["docs/spec.pdf", "src/auth.ts"],
        inlineImages: [],
        contexts: [],
        provider: "anthropic",
        model: "claude-sonnet-4-5",
        reasoning: "high",
        variant: null,
      },
    ]);
    const linked = store.activeBoard.cards.find((c) => c.id === card.id);
    expect(linked?.columnId).toBe("in-progress");
    expect(linked?.sessionId).toBe("sess-1");

    // Second click reopens the linked session directly
    expect(await store.openInChat(board.id, card.id)).toBe(true);
    expect(fake.opened).toEqual([{ projectPath: "/work/alpha", sessionId: "sess-1" }]);

    // Dirty IDE prevents switching to another project
    const other = store.createCard(board.id, {
      columnId: "backlog",
      title: "Beta task",
      projectPath: "/work/beta",
    });
    if (!other) throw new Error("Expected second card");
    fake.setIdeDirty(true);
    expect(await store.openInChat(board.id, other.id)).toBe(false);
  });

  test("simulates tactile pendulum swing and respects reduced motion while dragging cards", () => {
    const rect = { left: 100, top: 100, width: 280, height: 110 };
    const leftPinch = createCardPhysics(rect, { x: 130, y: 118 });
    const rightPinch = createCardPhysics(rect, { x: 350, y: 118 });
    const bottomPinch = createCardPhysics(rect, { x: 240, y: 196 });

    expect(leftPinch.gravityAngle).toBeGreaterThan(0);
    expect(rightPinch.gravityAngle).toBeLessThan(0);
    expect(leftPinch.hangBias).toBeGreaterThan(bottomPinch.hangBias);

    let state = createCardPhysics(rect, { x: 240, y: 120 });
    let pointerX = 240;
    for (let i = 0; i < 15; i += 1) {
      pointerX += 28;
      state = stepCardPhysics(state, { x: pointerX, y: 120 }, 1 / 60);
    }
    expect(state.angle).toBeGreaterThan(4);
    expect(state.scale).toBeGreaterThan(1.01);

    let minAngleAfterStop = state.angle;
    for (let i = 0; i < 45; i += 1) {
      state = stepCardPhysics(state, { x: pointerX, y: 120 }, 1 / 60);
      if (state.angle < minAngleAfterStop) minAngleAfterStop = state.angle;
    }
    expect(minAngleAfterStop).toBeLessThan(0);

    const style = cardPhysicsStyle(state);
    expect(style).toContain("translate3d(");
    expect(style).toContain("rotateZ(");
    expect(style).toContain("transform-origin:");
    expect(style).toContain("--kb-shadow-y:");

    const flat = stepCardPhysics(
      createCardPhysics(rect, { x: 130, y: 120 }, true),
      { x: 320, y: 160 },
      1 / 60,
      true,
    );
    expect(flat.angle).toBe(0);
    expect(flat.tiltX).toBe(0);
    expect(flat.tiltY).toBe(0);
    expect(flat.scale).toBe(1);
  });

  test("resolves drop slot by card midpoints while skipping the dragged card", () => {
    const cards = [
      { id: "c1", midY: 120 },
      { id: "c2", midY: 220 },
      { id: "c3", midY: 320 },
    ];
    expect(resolveDropSlot("backlog", cards, 90, "c2")).toEqual({
      columnId: "backlog",
      beforeCardId: "c1",
    });
    expect(resolveDropSlot("backlog", cards, 210, "c2")).toEqual({
      columnId: "backlog",
      beforeCardId: "c3",
    });
    expect(resolveDropSlot("backlog", cards, 400, "c2")).toEqual({ columnId: "backlog" });
  });
});
