import { afterEach, expect, test } from "bun:test";
import type { AtlasDocument } from "../../shared/atlas";
import type { DocumentBuffer as Buffer } from "../../ui/src/lib/atlas/document.svelte";
import type { FileViewer as Viewer } from "../../ui/src/lib/file-viewer.svelte";
import type { IdeWorkspace as Workspace } from "../../ui/src/lib/ide.svelte";
import type { AgentCommand, AgentEvent } from "../../ui/src/lib/types";
import "../helpers/svelte-runes";

const { FileViewer } = (await import("../../ui/src/lib/file-viewer.svelte")) as {
  FileViewer: new () => Viewer;
};
const { IdeWorkspace } = (await import("../../ui/src/lib/ide.svelte")) as {
  IdeWorkspace: new () => Workspace;
};
const { DocumentBuffer } = (await import("../../ui/src/lib/atlas/document.svelte")) as {
  DocumentBuffer: typeof Buffer;
};

const originalWindow = globalThis.window;
afterEach(() => {
  globalThis.window = originalWindow;
});

type Request = Extract<AgentCommand, { requestId: string }>;

function bridge(respond: (command: Request) => object): void {
  const listeners = new Set<(event: AgentEvent) => void>();
  globalThis.window = {
    desktop: {
      agent: {
        onEvent(listener: (event: AgentEvent) => void) {
          listeners.add(listener);
          return () => listeners.delete(listener);
        },
        send(command: AgentCommand) {
          if (!("requestId" in command)) return;
          queueMicrotask(() => {
            const response = {
              type: "response",
              requestId: command.requestId,
              ...respond(command),
            } as AgentEvent;
            for (const listener of listeners) listener(response);
          });
        },
      },
    },
  } as unknown as Window & typeof globalThis;
}

test("the viewer hands a file to its host and stays closed", async () => {
  bridge(() => ({ ok: false, error: "unused" }));
  const viewer = new FileViewer();
  const taken: unknown[] = [];
  viewer.host = (path, line) => {
    taken.push([path, line]);
    return path !== "log.txt";
  };
  await viewer.open("src/a.ts:12");
  expect(taken).toEqual([["src/a.ts", 12]]);
  expect(viewer.current).toBeNull();
  await viewer.open("log.txt");
  expect(viewer.current?.path).toBe("log.txt");
});

test("a file tab reads without moving the editor, and reaches a line when already open", async () => {
  const text = "a\nb\nc";
  bridge(() => ({
    ok: true,
    file: { path: "src/a.ts", text, size: 5, hash: "h", truncated: false, binary: false },
  }));
  const ide = new IdeWorkspace();
  await ide.load("src/a.ts");
  expect(ide.tabs.map((tab) => tab.path)).toEqual(["src/a.ts"]);
  expect(ide.activePath).toBeNull();
  await ide.openAt("src/a.ts", 3);
  expect(ide.location).toMatchObject({ path: "src/a.ts", line: 3 });
  const first = ide.location?.token;
  await ide.openAt("src/a.ts", 2);
  expect(ide.location?.line).toBe(2);
  expect(ide.location?.token).toBeGreaterThan(first ?? 0);
  expect(ide.tabs).toHaveLength(1);
});

test("one Atlas page open twice never loses either text", async () => {
  let disk: AtlasDocument = {
    space: "project",
    path: "plan.md",
    text: "start",
    revision: "1",
    backlinks: [],
    outdated: [],
    proposals: 0,
  };
  bridge((command) => {
    const request = command as unknown as { type: string; expectedRevision?: string; text: string };
    if (request.type === "atlas.proposals.list") return { ok: true, proposals: [] };
    if (request.type === "atlas.read") return { ok: true, ...disk };
    if (request.expectedRevision !== disk.revision)
      return { ok: false, error: "conflict", code: "conflict" };
    disk = { ...disk, text: request.text, revision: `${Number(disk.revision) + 1}` };
    return { ok: true, revision: disk.revision };
  });
  const screen = new DocumentBuffer(disk, "Plan", () => {});
  const tab = new DocumentBuffer(disk, "Plan", () => {});
  screen.edit("from the screen");
  tab.edit("from the tab");
  expect(await screen.flush()).toBe(true);
  expect(await tab.flush()).toBe(false);
  expect(disk.text).toBe("from the screen");
  expect(tab.text).toBe("from the tab");
  expect(tab.theirs?.text).toBe("from the screen");
  screen.dispose();
  tab.dispose();
});
