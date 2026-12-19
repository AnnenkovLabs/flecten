import { afterEach, expect, test } from "bun:test";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { z } from "zod";
import { createConversation } from "../../src/app/conversation";
import { conversationOptions } from "../../src/app/conversation-options";
import { HarnessConfigSchema } from "../../src/config/schema";
import type { SessionOptions } from "../../src/core/session/options";
import type { Event } from "../../src/core/types";
import type { ModelEvent } from "../../src/providers/types";
import { loadSessionMedia, saveSessionMedia } from "../../src/store/attachments";
import { sessionPaths } from "../../src/store/paths";
import { builtinTools } from "../../src/tools/builtin";
import { ToolRegistry } from "../../src/tools/registry";
import { defineTool } from "../../src/tools/types";
import { scriptedProvider } from "../helpers/fake-provider";
import { bunCommand } from "../helpers/terminal-fixtures";

const ONE_PIXEL_PNG = Buffer.from(
  "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+/l9sAAAAASUVORK5CYII=",
  "base64",
);

const cleanups: Array<() => Promise<void>> = [];
afterEach(async () => {
  for (const fn of cleanups.splice(0)) await fn();
});

async function until(predicate: () => boolean, label = "condition") {
  const deadline = Date.now() + 5_000;
  while (!predicate()) {
    if (Date.now() > deadline) throw new Error(`Timed out waiting for ${label}`);
    await Bun.sleep(5);
  }
}

const call = (name: string, args: unknown, id: string = crypto.randomUUID()): ModelEvent[] => [
  { type: "tool_call", name, args, id },
  { type: "done", reason: "tool_use" },
];
const text = (delta: string): ModelEvent[] => [
  { type: "text", delta },
  { type: "done", reason: "end" },
];

test("2.1B & 2.7B: Talker and Worker keep isolated ReadTrackers across updates, both roles can load skills, and Talker skill auth never blocks Worker", async () => {
  const cwd = await mkdtemp(join(tmpdir(), "flecten-p0-roles-"));
  cleanups.push(() => rm(cwd, { recursive: true, force: true }));
  const config = HarnessConfigSchema.parse({ useDefaults: false, catalog: { autoRefresh: false } });
  const skillTool = defineTool({
    name: "skill",
    description: "skill test tool",
    schema: z.object({}),
    async execute() {
      return { ok: true, output: "skill" };
    },
  });
  const baseTools = new ToolRegistry([...builtinTools(), skillTool], {
    limits: config.tools,
    authorize: (tool, context) =>
      context.sessionId === "s_talker" && (tool.name === "read" || tool.name === "bash")
        ? "Blocked by Talker skill allowed-tools"
        : undefined,
  });
  const options: SessionOptions = {
    cwd,
    sessionId: "s_talker",
    provider: scriptedProvider([]),
    providerId: "fake",
    model: "fake",
    tools: baseTools,
    system: "unused",
    limits: config.tools,
    maxOutputTokens: 2000,
    context: { window: 100_000, reserve: 2000 },
    loop: config.loop,
    logDir: (id) => join(cwd, id, "logs"),
  };

  const first = await conversationOptions(options, config, [], async () => ({}));
  expect(first.talker.reads).toBeDefined();
  expect(first.worker.reads).toBeDefined();
  expect(first.talker.reads).not.toBe(first.worker.reads);
  expect(first.talker.tools.get("skill")).toBeDefined();
  expect(first.worker.tools.get("skill")).toBeDefined();

  // Talker reading a file must never blind Worker when Worker reads the same file/range.
  const sampleFile = join(cwd, "sample.txt");
  await Bun.write(sampleFile, "line 1\nline 2\nline 3\n");
  const readTool = first.talker.tools.get("read");
  if (!readTool || !first.talker.reads || !first.worker.reads)
    throw new Error("Expected read tool and trackers");
  const talkerRead = await readTool.execute(
    { path: "sample.txt" },
    {
      cwd,
      logDir: cwd,
      sessionId: "s_talker",
      limits: config.tools,
      signal: new AbortController().signal,
      reads: first.talker.reads,
    },
  );
  expect(talkerRead.ok).toBe(true);
  expect(talkerRead.output).toContain("line 1");
  const workerReadTool = first.worker.tools.get("read");
  if (!workerReadTool) throw new Error("Expected worker read tool");
  const workerRead = await workerReadTool.execute(
    { path: "sample.txt" },
    {
      cwd,
      logDir: cwd,
      sessionId: "s_talker_worker",
      limits: config.tools,
      signal: new AbortController().signal,
      reads: first.worker.reads,
    },
  );
  expect(workerRead.ok).toBe(true);
  expect(workerRead.output).toContain("line 1");
  expect(workerRead.output).toContain("line 3");

  // Talker skill restriction keyed by options.sessionId ("s_talker") must not block Worker.
  const workerReads = first.worker.reads;
  if (!workerReads) throw new Error("Expected worker ReadTracker");
  const ctx = {
    cwd,
    logDir: cwd,
    limits: config.tools,
    signal: new AbortController().signal,
    reads: workerReads,
  };
  expect(first.talker.tools.authorize("read", { ...ctx, sessionId: "s_talker" })).toContain(
    "Blocked by Talker skill",
  );
  expect(
    first.worker.tools.authorize("read", { ...ctx, sessionId: "s_talker_worker" }),
  ).toBeUndefined();
  expect(
    first.worker.tools.authorize("bash", { ...ctx, sessionId: "s_talker_worker" }),
  ).toBeUndefined();

  // Re-configuring on update() preserves the same per-role ReadTrackers.
  const second = await conversationOptions(options, config, [], async () => ({}));
  expect(second.talker.reads).toBe(first.talker.reads);
  expect(second.worker.reads).toBe(first.worker.reads);
});

test("2.2: Talker forwards selected attachments and per-attachment comments to Worker on start and steer (including saved .bin and deleted temp fallback)", async () => {
  const cwd = await mkdtemp(join(tmpdir(), "flecten-p0-attach-"));
  const tempImage = join(cwd, "mockup-temp.png");
  const extraTemp = join(cwd, "detail-temp.png");
  const notesFile = join(cwd, "spec.md");
  const releaseFile = join(cwd, "release");
  await Bun.write(tempImage, ONE_PIXEL_PNG);
  await Bun.write(extraTemp, ONE_PIXEL_PNG);
  await Bun.write(notesFile, "Header must be 56px tall.");

  const config = HarnessConfigSchema.parse({ useDefaults: false, catalog: { autoRefresh: false } });
  const parentId = "s_attach";
  const savedRefs = await saveSessionMedia(cwd, parentId, [
    { mediaType: "image/png", data: ONE_PIXEL_PNG.toString("base64"), name: "mockup-temp.png" },
  ]);
  const savedRef = savedRefs[0];
  if (!savedRef) throw new Error("Expected saved media ref");
  const binPath = join(sessionPaths(cwd, parentId).attachments, `${savedRef.id}.bin`);

  const baseTalker = scriptedProvider([
    call("worker", {
      operation: "start",
      task: "Implement the layout from the attached mockup.",
      attachments: [
        { path: binPath, comment: "Match the header spacing and button alignment." },
        { path: notesFile, comment: "Follow the exact header height." },
      ],
    }),
    text("<status><p>Работаю над макетом.</p></status>"),
    call("worker", {
      operation: "steer",
      message: "Also update the sidebar based on this second screenshot.",
      attachments: [{ path: extraTemp, comment: "Keep the sidebar 240px wide." }],
    }),
    text("<status><p>Уточнение передано.</p></status>"),
    text("<summary><p>Макет готов.</p></summary>"),
  ]);
  // Delete extraTemp deterministically right before Talker's steer turn (after Talker already persisted it).
  const talker = {
    ...baseTalker,
    async *stream(request: Parameters<typeof baseTalker.stream>[0], signal: AbortSignal) {
      if (baseTalker.requests.length === 2) await rm(extraTemp, { force: true });
      yield* baseTalker.stream(request, signal);
    },
  };

  const waitCommand = await bunCommand(
    cwd,
    'process.stdout.write("waiting\\n"); while (!(await Bun.file("release").exists())) await Bun.sleep(20);',
  );
  const worker = scriptedProvider([
    call("bash", { command: waitCommand }),
    text("<summary>Implemented mockup and sidebar.</summary>"),
  ]);

  const events: Event[] = [];
  const options: SessionOptions = {
    cwd,
    sessionId: parentId,
    provider: talker,
    providerId: "fake",
    model: "fake",
    modalities: ["text", "image"],
    tools: new ToolRegistry(builtinTools(), { limits: config.tools }),
    system: "unused",
    limits: config.tools,
    maxOutputTokens: 2000,
    context: { window: 100_000, reserve: 2000 },
    loop: config.loop,
    logDir: (id) => join(cwd, id, "logs"),
    saveMedia: (id, parts) => saveSessionMedia(cwd, id, parts),
    loadMedia: (id, refs) => loadSessionMedia(cwd, id, refs),
  };
  const session = await createConversation(options, {
    events: [],
    configure: async (current, execute) => {
      const roles = await conversationOptions(current, config, [], execute);
      return {
        talker: { ...roles.talker, provider: talker },
        worker: { ...roles.worker, provider: worker },
      };
    },
  });
  session.subscribe((event) => events.push(event));
  cleanups.push(async () => {
    await session.dispose();
    await rm(cwd, { recursive: true, force: true });
  });

  await session.send({
    type: "run",
    prompt: "Сделай вёрстку по макету",
    attachments: [tempImage],
  });
  await until(
    () =>
      events.some((event) => event.type === "worker.event" && event.event.type === "tool.output"),
    "worker command running",
  );

  // Worker received the native image part decoded from Talker's saved .bin, the text file, AND Talker's comments!
  const firstUserMsg = worker.requests[0]?.messages[0];
  expect(firstUserMsg?.role).toBe("user");
  if (firstUserMsg?.role === "user") {
    expect(firstUserMsg.content).toContain("# Attached files");
    expect(firstUserMsg.content).toContain("Match the header spacing and button alignment.");
    expect(firstUserMsg.content).toContain("Follow the exact header height.");
    expect(firstUserMsg.content).toContain("Header must be 56px tall.");
    expect(firstUserMsg.images?.length).toBe(1);
    expect(firstUserMsg.images?.[0]?.mediaType).toBe("image/png");
  }

  // Steer Worker with extraTemp (deleted right before Talker emits steer so relay recovers saved media).
  await session.send({
    type: "run",
    prompt: "Ещё поправь сайдбар",
    attachments: [extraTemp],
  });
  await Bun.write(releaseFile, "ready");
  await until(
    () =>
      events.some(
        (event) => event.type === "worker.event" && event.event.type === "session.finished",
      ),
    "worker finish",
  );

  // Worker's second turn received the steered attachment image AND Talker's steer comment!
  const steeredMessages = worker.requests.at(-1)?.messages ?? [];
  const steerMsg = steeredMessages.find(
    (m) => m.role === "user" && m.content.includes("Keep the sidebar 240px wide."),
  );
  expect(steerMsg).toBeDefined();
  if (steerMsg?.role === "user") {
    expect(steerMsg.images?.length).toBe(1);
    expect(steerMsg.images?.[0]?.mediaType).toBe("image/png");
  }
});

test("2.3: Worker stopReason 'end' after page_blocked never flips to pass: true or accepted", async () => {
  const cwd = await mkdtemp(join(tmpdir(), "flecten-p0-blocked-"));
  const config = HarnessConfigSchema.parse({ useDefaults: false, catalog: { autoRefresh: false } });
  const talker = scriptedProvider([
    call("worker", { operation: "start", task: "Complete the authentication fixture." }),
    text("<status><p>Проверяю.</p></status>"),
    text("<status><p>Нужен файл фикстуры.</p></status>"),
  ]);
  const worker = scriptedProvider([
    call("context", {
      op: "block",
      summary: "Missing fixture file.",
      evidence: ["read failed"],
      next: "Supply fixture.txt",
    }),
  ]);
  const events: Event[] = [];
  const options: SessionOptions = {
    cwd,
    sessionId: "s_blocked",
    provider: talker,
    providerId: "fake",
    model: "fake",
    tools: new ToolRegistry(builtinTools(), { limits: config.tools }),
    system: "unused",
    limits: config.tools,
    maxOutputTokens: 2000,
    context: { window: 100_000, reserve: 2000 },
    loop: config.loop,
    pages: () => ({ write: async () => "pages/1.md" }),
    logDir: (id) => join(cwd, id, "logs"),
  };
  const session = await createConversation(options, {
    events: [],
    configure: async (current, execute) => {
      const roles = await conversationOptions(current, config, [], execute);
      return {
        talker: { ...roles.talker, provider: talker },
        worker: { ...roles.worker, provider: worker },
      };
    },
  });
  session.subscribe((event) => events.push(event));
  cleanups.push(async () => {
    await session.dispose();
    await rm(cwd, { recursive: true, force: true });
  });

  await session.send({ type: "run", prompt: "Сделай фикстуру" });
  await until(
    () =>
      events.some(
        (event) => event.type === "worker.acceptance" && event.acceptance.phase === "unconfirmed",
      ),
    "unconfirmed phase",
  );
  const status = (await session.send({ type: "status" })) as {
    worker: { result?: { pass?: boolean }; acceptance?: { phase?: string } };
  };
  expect(status.worker.result?.pass).toBe(false);
  expect(status.worker.acceptance?.phase).toBe("unconfirmed");
  expect(
    events.some(
      (event) => event.type === "worker.acceptance" && event.acceptance.phase === "accepted",
    ),
  ).toBe(false);
});
