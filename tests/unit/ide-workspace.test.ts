import { afterEach, expect, test } from "bun:test";
import type { TwinSnapshot } from "../../shared/twin";
import type { IdeWorkspace as Workspace } from "../../ui/src/lib/ide.svelte";
import type { AgentCommand, AgentEvent, AgentFilePreview } from "../../ui/src/lib/types";
import "../helpers/svelte-runes";

const { IdeWorkspace } = (await import("../../ui/src/lib/ide.svelte")) as {
  IdeWorkspace: new () => Workspace;
};

const originalWindow = globalThis.window;
const opened: InstanceType<typeof IdeWorkspace>[] = [];
function workspace() {
  const ide = new IdeWorkspace();
  opened.push(ide);
  return ide;
}
afterEach(() => {
  // Its draft timers would write into the window of the next test.
  for (const ide of opened.splice(0)) ide.reset();
  globalThis.window = originalWindow;
});

type Request = Extract<AgentCommand, { requestId: string }>;
type Response = Extract<AgentEvent, { type: "response" }>;

function bridge(
  respond: (command: Request) => Promise<Omit<Response, "requestId" | "type">>,
): void {
  const listeners = new Set<(event: AgentEvent) => void>();
  globalThis.window = {
    desktop: {
      agent: {
        onEvent(listener: (event: AgentEvent) => void) {
          listeners.add(listener);
          return () => listeners.delete(listener);
        },
        send(command: AgentCommand) {
          if (!("requestId" in command)) throw new Error("expected request");
          void respond(command).then((result) => {
            for (const listener of listeners) {
              listener({ type: "response", requestId: command.requestId, ...result });
            }
          });
        },
      },
    },
  } as unknown as Window & typeof globalThis;
}

function file(text: string): AgentFilePreview {
  return { path: "src/a.ts", text, size: text.length, hash: text, truncated: false, binary: false };
}

test("IDE uses validated partial-index metadata and clears it for another project", async () => {
  let limited: boolean | undefined = true;
  let files = ["src/a.ts"];
  bridge(async () => ({
    ok: true,
    files,
    ...(limited === undefined ? {} : { limited }),
  }));
  const ide = workspace();
  await ide.requestRefresh();
  expect(ide.filesLimited).toBe(true);
  ide.reset();
  expect(ide.filesLimited).toBe(false);
  limited = undefined;
  files = Array.from({ length: 5_000 }, (_, index) => `${index}.txt`);
  await ide.requestRefresh();
  expect(ide.files).toHaveLength(5_000);
  expect(ide.filesLimited).toBe(false);
});

test("IDE keeps drafts through refresh, conflicts and dirty-close cancellation", async () => {
  let disk = "initial";
  bridge(async (command) => {
    if (command.type === "files.list") return { ok: true, files: ["src/a.ts"] };
    if (command.type === "files.write") {
      if (command.expectedHash !== disk)
        return { ok: false, error: "File changed on disk. Reload before saving." };
      disk = command.text;
    }
    return { ok: true, file: file(disk) };
  });
  const ide = workspace();
  await ide.open("src/a.ts");
  ide.update("src/a.ts", "my draft");
  disk = "agent edit";
  await ide.requestRefresh();
  expect(ide.active?.text).toBe("my draft");
  expect(ide.active?.changedOnDisk).toBe(true);
  expect(await ide.save()).toBe(false);
  expect(ide.active?.text).toBe("my draft");
  expect(ide.active?.error).toContain("File changed on disk");
  ide.close("src/a.ts");
  expect(ide.pending).toEqual({ path: "src/a.ts", action: "close" });
  await ide.resolvePending("cancel");
  expect(ide.tabs).toHaveLength(1);
  await ide.reload();
  await ide.resolvePending("discard");
  expect(ide.active?.text).toBe("agent edit");
  ide.update("src/a.ts", "saved edit");
  expect(await ide.save()).toBe(true);
  expect(disk).toBe("saved edit");
  expect(ide.dirty).toBe(false);
});

test("IDE ignores reads from an old project and preserves edits made during a save", async () => {
  let releaseRead: ((file: AgentFilePreview) => void) | undefined;
  bridge(async () => ({
    ok: true,
    file: await new Promise<AgentFilePreview>((resolve) => {
      releaseRead = resolve;
    }),
  }));
  const ide = workspace();
  const opening = ide.open("src/a.ts");
  ide.reset();
  releaseRead?.(file("old project"));
  await opening;
  expect(ide.tabs).toHaveLength(0);
  let releaseSave: (() => void) | undefined;
  bridge(async (command) => {
    if (command.type === "files.write") {
      await new Promise<void>((resolve) => {
        releaseSave = resolve;
      });
      return { ok: true, file: file(command.text) };
    }
    return { ok: true, file: file("initial") };
  });
  await ide.open("src/a.ts");
  ide.update("src/a.ts", "first edit");
  const saving = ide.save();
  ide.update("src/a.ts", "next edit");
  releaseSave?.();
  await saving;
  expect(ide.active?.text).toBe("next edit");
  expect(ide.active?.savedText).toBe("first edit");
  expect(ide.dirty).toBe(true);
});

test("a saved edit teaches Twin only after an explicit rule and preserves the pending lesson on failure", async () => {
  let disk = "console.log('order')";
  let rejectLesson = true;
  const sent: Request[] = [];
  const twin: TwinSnapshot = {
    enabled: true,
    sources: [],
    candidates: [],
    entries: [],
    training: {
      state: "idle",
      message: "",
      sessions: 0,
      messages: 0,
      usage: { input: 0, output: 0, cached: 0 },
      provider: "test",
      model: "model",
    },
    limits: {
      maxCandidates: 12,
      maxProfileEntries: 200,
    },
  };
  bridge(async (command) => {
    sent.push(command);
    if (command.type === "files.write") disk = command.text;
    if (command.type === "twin.teach")
      return rejectLesson ? { ok: false, error: "Try again" } : { ok: true, twin };
    return { ok: true, file: file(disk) };
  });
  const ide = workspace();
  await ide.open("src/a.ts");
  ide.update("src/a.ts", "logger.info('order')");
  expect(await ide.save()).toBe(true);
  expect(sent.map((command) => command.type)).toEqual(["files.read", "files.write"]);
  expect(ide.correction.pending).toMatchObject({
    path: "src/a.ts",
    before: "console.log('order')",
    after: "logger.info('order')",
  });
  const id = ide.correction.pending?.id ?? -1;
  expect(await ide.correction.teach(id, "", "when logging")).toBe(false);
  expect(sent).toHaveLength(2);
  expect(await ide.correction.teach(id, "Use logger.info.", "when logging")).toBe(false);
  expect(ide.correction.error).toBe("Try again");
  expect(ide.correction.pending?.id).toBe(id);
  rejectLesson = false;
  expect(await ide.correction.teach(id, "Use logger.info.", "when logging")).toBe(true);
  expect(sent.at(-1)).toMatchObject({
    type: "twin.teach",
    path: "src/a.ts",
    content: "Use logger.info.",
    appliesWhen: "when logging",
    before: "console.log('order')",
    after: "logger.info('order')",
  });
  expect(ide.correction.pending).toBeNull();
  expect(ide.correction.taughtPath).toBe("src/a.ts");
  ide.reset();
  expect(ide.correction.taughtPath).toBe("");
});

test("unsaved text comes back after a restart and never writes over a newer file", async () => {
  const drafts = new Map<string, { path: string; text: string; hash: string }>();
  let disk = "one";
  bridge(async (command) => {
    if (command.type === "files.drafts") return { ok: true, drafts: [...drafts.values()] };
    if (command.type === "files.draft") {
      const { path, text, hash } = command;
      if (text === undefined || hash === undefined) drafts.delete(path);
      else drafts.set(path, { path, text, hash });
      return { ok: true };
    }
    if (command.type === "files.write") {
      if (command.expectedHash !== disk) return { ok: false, error: "File changed on disk." };
      disk = command.text;
    }
    return { ok: true, file: file(disk) };
  });
  drafts.set("src/a.ts", { path: "src/a.ts", text: "typed", hash: "one" });
  disk = "two";
  const ide = workspace();
  await ide.restoreDrafts();
  const document = ide.active;
  expect([document?.text, document?.changedOnDisk, ide.dirty]).toEqual(["typed", true, true]);
  expect(await ide.save()).toBe(false);
  expect(disk).toBe("two");
  ide.close("src/a.ts");
  await ide.resolvePending("discard");
  await Bun.sleep(0);
  expect(drafts.size).toBe(0);
});
