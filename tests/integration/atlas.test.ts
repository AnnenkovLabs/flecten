import { expect, test } from "bun:test";
import { mkdir, mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import {
  AtlasBoardSchema,
  AtlasDocumentSchema,
  AtlasProposalSchema,
  AtlasTreeSchema,
} from "../../shared/atlas";
import type { AtlasCommandType } from "../../src/app/atlas-handlers";
import { unfinished } from "../../src/app/atlas-unfinished";
import { createHandlers } from "../../src/app/server-handlers";
import { createAppService } from "../../src/app/service";
import type { AppService } from "../../src/app/service-types";
import { Atlas } from "../../src/atlas/atlas";
import { Proposals } from "../../src/atlas/proposals";
import { Space } from "../../src/atlas/space";
import type { Event } from "../../src/core/types";
import { readTolerant } from "../../src/store/events/envelope";
import { listSessions, recordSessionEvent, sessionIndexPath } from "../../src/store/events/index";
import { sessionPaths } from "../../src/store/paths";
import { atlasTool } from "../../src/tools/atlas/run";
import { builtinTools } from "../../src/tools/builtin";
import { ToolRegistry } from "../../src/tools/registry";
import { ReadTracker } from "../../src/tools/util/read-tracker";
import { appendEvent } from "../helpers/append-event";

test("Atlas keeps page bytes, guards revisions and proposals, and imports boards once", async () => {
  const cwd = await mkdtemp(join(tmpdir(), "flecten-atlas-"));
  const profile = process.env.FLECTEN_PROFILE;
  process.env.FLECTEN_PROFILE = join(cwd, "profile");
  try {
    const app = await createAppService(cwd);
    try {
      const handlers = createHandlers(app, () => {});
      const send = async (type: AtlasCommandType, input: Record<string, unknown> = {}) =>
        handlers[type]({ type, space: "project", ...input });
      const path = "specs/auth.md";
      const unknown = "owner:   'A: B'  # keep\r\nextra:\r\n  nested: [a, b]\r\n";
      const body = "Use [[Sessions]].  \r\n\r\nLast line";
      const text = `---\r\ntitle: Auth\r\n${unknown}tags:\r\n  - auth\r\n---\r\n${body}`;
      const created = await send("atlas.write", { path, text, expectedRevision: null });
      expect(AtlasTreeSchema.parse(await send("atlas.tree")).entries).toContainEqual(
        expect.objectContaining({ path, title: "Auth", author: "user" }),
      );
      await send("atlas.link", { path, sessionId: "s_test" });
      const read = async () => AtlasDocumentSchema.parse(await send("atlas.read", { path }));
      const page = await read();
      expect(page.text).toContain(unknown);
      expect(page.text).toEndWith(body);
      expect(page.text).toBe(await readFile(join(cwd, ".atlas", path), "utf8"));
      await expect(
        send("atlas.write", { path, text, expectedRevision: created?.revision }),
      ).rejects.toMatchObject({ code: "conflict", revision: page.revision });
      await expect(send("atlas.read", { path: "../escape.md" })).rejects.toMatchObject({
        code: "invalid_path",
      });

      const limits = app.settings().config.tools;
      const tools = new ToolRegistry(builtinTools(false, app.atlas), { limits });
      const change = page.text.replace(body, "Use a short session.");
      const result = await tools.run(
        {
          id: "edit",
          name: "atlas",
          args: { operation: "write", path, text: change, summary: "Shorten sessions" },
        },
        {
          cwd,
          sessionId: "s_test",
          logDir: join(cwd, "logs"),
          reads: new ReadTracker(),
          limits,
          signal: AbortSignal.timeout(5000),
        },
      );
      expect(result.ok).toBe(true);
      expect((await read()).revision).toBe(page.revision);
      const proposals = async () =>
        AtlasProposalSchema.array().parse(
          (await send("atlas.proposals.list", { path }))?.proposals,
        );
      const pending = await proposals();
      expect(pending).toHaveLength(1);
      expect(pending[0]).toMatchObject({
        baseRevision: page.revision,
        base: page.text,
        summary: "Shorten sessions",
      });
      const accepted = await send("atlas.proposals.accept", { id: pending[0]?.id });
      const updated = await read();
      expect(accepted?.revision).toBe(updated.revision);
      expect(updated.text).toEndWith("Use a short session.");
      expect(await proposals()).toEqual([]);

      const now = new Date().toISOString();
      const times = { createdAt: now, updatedAt: now };
      const board = {
        id: "work",
        name: "Work",
        columns: [{ id: "open", title: "Open" }],
        ...times,
      };
      const card = { id: "task", title: "Review auth", description: "Read the spec.", ...times };
      const folder = "boards/work";
      await send("atlas.board.save", { path: folder, board });
      const saved = await send("atlas.card.save", {
        board: folder,
        card: { ...card, status: "open" },
      });
      const get = async (path: string) =>
        AtlasBoardSchema.parse(await send("atlas.board.get", { path }));
      expect((await get(folder)).cards[0]).toMatchObject({
        id: card.id,
        description: card.description,
        status: "open",
        revision: saved?.revision,
      });
      const legacy = {
        ...board,
        id: "old",
        scope: { kind: "project", path: cwd },
        cards: [{ ...card, columnId: "open" }],
      };
      const state = { version: 1, activeBoardId: legacy.id, boards: [legacy] };
      const imported = await send("atlas.import.kanban", { state });
      expect(imported?.boards).toEqual([{ id: "old", space: "project", path: "boards/old" }]);
      expect((await get("boards/old")).cards[0]?.status).toBe("open");
      expect((await send("atlas.import.kanban", { state }))?.boards).toEqual([]);
    } finally {
      await app.dispose();
    }
  } finally {
    if (profile === undefined) delete process.env.FLECTEN_PROFILE;
    else process.env.FLECTEN_PROFILE = profile;
    await rm(cwd, { recursive: true, force: true });
  }
});

test("One damaged file never hides the rest of a space", async () => {
  const cwd = await mkdtemp(join(tmpdir(), "flecten-atlas-"));
  const root = join(cwd, ".atlas");
  const signal = AbortSignal.timeout(20_000);
  try {
    await mkdir(join(root, "boards/broken"), { recursive: true });
    await Promise.all([
      writeFile(join(root, "plain.md"), "No header, see [[good]]."),
      writeFile(join(root, "good.md"), "---\ntitle: Good\n---\nText"),
      writeFile(join(root, "wrong.md"), "---\ntitle: Wrong\ntype: essay\n---\nSee [[good]]."),
      writeFile(join(root, "yaml.md"), "---\ntitle: [oops\n---\nText"),
      writeFile(join(root, "empty.canvas"), ""),
      writeFile(join(root, "boards/broken/board.json"), "{"),
    ]);
    const space = new Space("project", root, null, new Proposals(join(cwd, "state")), cwd);
    const { entries } = await space.catalog(signal);
    expect(entries.map(({ path, kind, title }) => [path, kind, title]).sort()).toEqual([
      ["boards", "folder", "boards"],
      ["boards/broken", "board", "broken"],
      ["empty.canvas", "canvas", "empty"],
      ["good.md", "page", "Good"],
      ["plain.md", "page", "plain"],
      ["wrong.md", "page", "Wrong"],
      ["yaml.md", "page", "yaml"],
    ]);
    expect((await space.read("yaml.md", signal)).text).toContain("[oops");
    expect(entries.find((entry) => entry.path === "plain.md")?.excerpt).toBe(
      "No header, see good.",
    );
    await space.move("good.md", "moved.md", signal);
    expect(await readFile(join(root, "plain.md"), "utf8")).toEndWith("No header, see [[moved]].");
    // A link by title survives a new title.
    const linked = await space.write("linked.md", "See [[Good]].", null, signal);
    expect(linked.revision).toBeString();
    const { text, revision } = await space.read("moved.md", signal);
    await space.write("moved.md", text.replace("title: Good", "title: Better"), revision, signal);
    expect(await readFile(join(root, "linked.md"), "utf8")).toEndWith("See [[moved]].");
  } finally {
    await rm(cwd, { recursive: true, force: true });
  }
});

test("Moving, deleting and restoring a page keeps its subpages with it", async () => {
  const cwd = await mkdtemp(join(tmpdir(), "flecten-atlas-"));
  const root = join(cwd, ".atlas");
  const state = join(cwd, "state");
  const signal = AbortSignal.timeout(20_000);
  const space = new Space("project", root, null, new Proposals(state), cwd);
  const paths = async () => (await space.catalog(signal)).entries.map(({ path }) => path);
  try {
    await space.write("a.md", "---\ntitle: Parent\n---\nText", null, signal);
    await space.write("a/b.md", "Subpage", null, signal);
    await space.write("c.md", "[[a/b]]", null, signal);

    await space.move("a.md", "d.md", signal);
    expect(await paths()).toContain("d/b.md");
    expect((await space.read("c.md", signal)).text).toEndWith("[[d/b]]");

    const { id } = await space.trash("d.md", signal);
    expect(await paths()).toEqual(["c.md"]);
    expect(await space.trashList(signal)).toEqual([
      expect.objectContaining({ id, path: "d.md", kind: "page", title: "Parent" }),
    ]);
    expect(await readFile(join(state, "atlas-trash", id, "files/d/b.md"), "utf8")).toEndWith(
      "Subpage",
    );

    await space.write("d.md", "Replacement", null, signal);
    expect(await space.restore(id, signal)).toEqual({ path: "d 2.md" });
    expect(await paths()).toContain("d 2/b.md");
    expect(await space.trashList(signal)).toEqual([]);
  } finally {
    await rm(cwd, { recursive: true, force: true });
  }
});

test("An agent's card update keeps omitted fields, its status must be a column, and reads stay fresh", async () => {
  const cwd = await mkdtemp(join(tmpdir(), "flecten-atlas-cards-"));
  const profile = process.env.FLECTEN_PROFILE;
  process.env.FLECTEN_PROFILE = join(cwd, "profile");
  const atlas = new Atlas(cwd);
  try {
    const signal = AbortSignal.timeout(10_000);
    const space = atlas.space("project");
    const now = new Date().toISOString();
    await space.saveBoard(
      "boards/work",
      {
        id: "work",
        name: "Work",
        columns: [{ id: "open", title: "Open", role: "custom" }],
        createdAt: now,
        updatedAt: now,
      },
      signal,
    );
    const tool = new ToolRegistry([atlasTool(atlas)], {
      limits: {
        maxOutputBytes: 50_000,
        maxOutputLines: 500,
        bashTimeoutMs: 5000,
        readLimitLines: 500,
      },
    });
    const run = (args: Record<string, unknown>) =>
      tool.run(
        { id: "c", name: "atlas", args: { board: "boards/work", ...args } },
        {
          cwd,
          sessionId: "s_test",
          logDir: join(cwd, "logs"),
          reads: new ReadTracker(),
          limits: {
            maxOutputBytes: 50_000,
            maxOutputLines: 500,
            bashTimeoutMs: 5000,
            readLimitLines: 500,
          },
          signal,
        },
      );
    const card = async () => (await space.board("boards/work", signal)).cards;

    const missing = await run({ operation: "card", id: "a" });
    expect(missing.error).toContain("title and status");
    const lost = await run({ operation: "card", id: "a", title: "A", status: "doing" });
    expect(lost.error).toContain("open (Open)");
    expect(await card()).toEqual([]);

    const description = "d".repeat(600);
    await run({
      operation: "card",
      id: "a",
      title: "A",
      status: "open",
      description,
      priority: "high",
      milestone: "m1",
    });
    expect((await run({ operation: "card", id: "a", title: "B" })).ok).toBe(true);
    expect((await card())[0]).toMatchObject({
      title: "B",
      status: "open",
      description,
      priority: "high",
      milestone: "m1",
    });

    const listed = await run({ operation: "read", path: "boards/work" });
    expect(listed.output).toContain("milestone: m1");
    expect(listed.output).toContain(`  ${"d".repeat(500)}`);
    expect(listed.output).not.toContain("d".repeat(501));
    const full = await run({ operation: "read", path: "boards/work/cards/a.md" });
    expect(full.output).toContain(description);

    await space.write("note.md", "---\ntitle: One\n---\nfirst", null, signal);
    expect((await space.catalog(signal)).documents.get("note.md")).toBe("first");
    await writeFile(
      join(cwd, ".atlas", "note.md"),
      "---\ntitle: Two\ncreated: x\nupdated: x\n---\nsecond!",
    );
    space.changed("note.md");
    expect((await space.catalog(signal)).documents.get("note.md")).toBe("second!");
    await rm(join(cwd, ".atlas", "note.md"));
    space.changed("note.md");
    expect((await space.catalog(signal)).documents.has("note.md")).toBe(false);
  } finally {
    atlas.close();
    if (profile === undefined) delete process.env.FLECTEN_PROFILE;
    else process.env.FLECTEN_PROFILE = profile;
    await rm(cwd, { recursive: true, force: true });
  }
});

test("Unfinished reads only listable journals and gives what reading them all gave", async () => {
  const cwd = await mkdtemp(join(tmpdir(), "flecten-unfinished-"));
  try {
    const started = { type: "session.started", provider: "t", model: "t", prompt: "Task" };
    const finished = (stopReason: string) => ({
      type: "session.finished",
      result: { stopReason, usage: { input: 1, output: 1, cached: 0 } },
    });
    const acceptance = (phase: string) => ({ type: "worker.acceptance", acceptance: { phase } });
    const state = (approvals: unknown[]) => ({
      type: "session.state",
      state: { approvals, questions: [] },
    });
    const note = { type: "message.finished", text: "Next step", reasoning: "", toolCalls: [] };
    const journals = {
      done: [started, note, finished("done")],
      accepted: [started, finished("stopped"), acceptance("accepted")],
      answered: [started, state([{}]), state([]), finished("done")],
      stopped: [started, note, finished("stopped")],
      refused: [started, finished("end"), acceptance("stopped")],
      interrupted: [started, note, { type: "run.interrupted" }],
      running: [started],
      waiting: [started, state([{}]), { type: "run.interrupted" }],
      again: [started, finished("done"), acceptance("accepted"), started, finished("stopped")],
    };
    for (const [id, events] of Object.entries(journals))
      for (const source of events) {
        const event = { ...source, sessionId: id } as unknown as Event;
        await appendEvent(sessionPaths(cwd, id).events, event);
        await recordSessionEvent(cwd, event);
      }
    const reads: string[] = [];
    const app = (strip: boolean) =>
      ({
        info: () => ({ cwd, projectRoot: cwd }),
        session: { activity: () => [] },
        listSessions: async () =>
          (await listSessions(cwd)).map((session) =>
            strip ? { ...session, attention: undefined } : session,
          ),
        readSession: async (id: string) => {
          reads.push(id);
          const { envelopes } = await readTolerant(sessionPaths(cwd, id).events);
          return envelopes.map((envelope) => envelope.event);
        },
      }) as unknown as AppService;
    const run = async (strip = false) => {
      reads.length = 0;
      return unfinished(app(strip), AbortSignal.timeout(10_000));
    };

    // Without the index facts every journal is read, which is how the list was built before.
    const all = await run(true);
    expect(reads).toHaveLength(Object.keys(journals).length);
    expect(Object.fromEntries(all.map((item) => [item.sessionId, item.state]))).toEqual({
      stopped: "stopped",
      refused: "stopped",
      interrupted: "interrupted",
      running: "running",
      waiting: "waiting",
      again: "stopped",
    });
    const listed = ["again", "interrupted", "refused", "running", "stopped", "waiting"];
    expect(await run()).toEqual(all);
    expect([...reads].sort()).toEqual(listed);

    // An index written before the field existed learns it from the journals once.
    const index = JSON.parse(await readFile(sessionIndexPath(cwd), "utf8"));
    for (const session of index.sessions) delete session.attention;
    await writeFile(sessionIndexPath(cwd), JSON.stringify(index));
    expect(await run()).toEqual(all);
    expect([...reads].sort()).toEqual(listed);
  } finally {
    await rm(cwd, { recursive: true, force: true });
  }
});
