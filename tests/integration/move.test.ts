import { expect, test } from "bun:test";
import { existsSync } from "node:fs";
import { mkdir, readFile, writeFile } from "node:fs/promises";
import { join } from "node:path";
import type { MoveLanded } from "../../shared/moves";
import { landPackage } from "../../src/move/land";
import { SandboxManager } from "../../src/sandbox/manager";
import type { SessionSummary } from "../../src/store/events/index";
import {
  carry,
  chat,
  computer,
  EVERYTHING,
  git,
  isolate,
  move,
  moveId,
  SESSION,
  saveEnv,
  state,
  temp,
  twoClones,
} from "../helpers/move";

isolate();

test("a chat arrives with its changes exactly, once, and returns into the folder it left", async () => {
  const folders = await twoClones();
  const [a, b] = [await computer(folders.a), await computer(folders.b)];
  await chat(a.project);
  const before = state(a.project);

  const id = moveId();
  const manifest = await carry(a, b, id);
  const first = await b.call<{ landed: MoveLanded }>("chat.move.land", { manifest });
  const { landed } = first;
  await a.call("chat.move.settle", { sessionId: SESSION, moveId: id, outcome: "left" });

  // `main` is checked out there, so the work has a branch and a copy of its own.
  expect(landed.place).toBe("sandbox");
  expect(landed.branch?.startsWith("flecten/")).toBe(true);
  expect(state(landed.folder)).toEqual(before);
  expect(state(a.project)).toEqual(before);
  expect(git(b.project, ...EVERYTHING)).toBe("");
  expect(await b.call<object>("chat.move.land", { manifest })).toEqual(first);
  expect(await new SandboxManager({ project: b.project }).list()).toHaveLength(1);
  const arrived = join(b.project, ".flecten", "sessions", SESSION);
  expect([...(await readFile(join(arrived, "attachments", "a.bin")))]).toEqual([0, 1, 2, 255]);
  expect(await readFile(join(arrived, "queue.json"), "utf8")).toContain("then test");
  const here = await b.call<{ sessions: SessionSummary[] }>("sessions.list");
  expect(here.sessions[0]?.moved?.state).toBe("arrived");
  const gone = await a.call<{ sessions: SessionSummary[] }>("sessions.list");
  expect(gone.sessions[0]?.moved?.state).toBe("left");
  expect(existsSync(join(a.project, ".flecten", "sessions", SESSION, "queue.json"))).toBe(false);

  // Back, with work done over there: the untouched folder takes it.
  await writeFile(join(landed.folder, "two"), "2 from there\n");
  const back = await move(b, a);
  expect(back.place).toBe("returned");
  expect(back.folder).toBe(a.project);
  expect(state(a.project)).toEqual(state(landed.folder));
  expect(await readFile(join(a.project, "two"), "utf8")).toBe("2 from there\n");

  // An edit made here meanwhile sends the next return into a copy and leaves the folder alone.
  const again = await move(a, b);
  expect(again.place).toBe("returned");
  await writeFile(join(a.project, "one"), "edited here\n");
  const edited = state(a.project);
  const aside = await move(b, a);
  expect(aside.place).toBe("sandbox");
  expect(state(a.project)).toEqual(edited);
}, 60_000);

test("a land cut off between the files and the chat lands again; a taken back one never does", async () => {
  const folders = await twoClones();
  const [a, b] = [await computer(folders.a), await computer(folders.b)];
  await chat(a.project);
  const id = moveId();
  const manifest = await carry(a, b, id);
  const sandboxes = new SandboxManager({ project: b.project });
  const host = {
    cwd: b.project,
    profile: b.profile,
    sandboxes: async () => sandboxes,
    deleteSession: async () => undefined,
  };

  const cut = landPackage(host, manifest, AbortSignal.timeout(30_000), () => {
    throw new Error("power cut");
  });
  await expect(cut).rejects.toThrow("power cut");
  const { landed } = await b.call<{ landed: MoveLanded }>("chat.move.land", { manifest });

  expect((await sandboxes.list()).map((sandbox) => sandbox.path)).toEqual([landed.folder]);
  expect(git(b.project, "branch", "--list", "flecten/*").trim().split("\n")).toHaveLength(1);

  const other = moveId();
  expect(await b.call<object>("chat.move.landed", { moveId: other, close: true })).toEqual({
    landed: null,
  });
  await expect(b.call("chat.move.land", { manifest: { ...manifest, id: other } })).rejects.toThrow(
    "taken back",
  );

  // Cut off inside the folder the chat left: everything goes back, then lands again.
  await a.call("chat.move.settle", { sessionId: SESSION, moveId: id, outcome: "left" });
  const departed = state(a.project);
  await writeFile(join(landed.folder, "two"), "2 from there\n");
  const back = await carry(b, a, moveId());
  const home = { ...host, cwd: a.project, profile: a.profile };
  const sameFolder = new SandboxManager({ project: a.project });
  await expect(
    landPackage(
      { ...home, sandboxes: async () => sameFolder },
      back,
      AbortSignal.timeout(30_000),
      () => {
        throw new Error("power cut");
      },
    ),
  ).rejects.toThrow("power cut");
  expect(await a.call<object>("chat.move.landed", { moveId: back.id })).toEqual({ landed: null });
  expect(state(a.project)).toEqual(departed);
  const returned = await a.call<{ landed: MoveLanded }>("chat.move.land", { manifest: back });
  expect(returned.landed.place).toBe("returned");
  expect(await readFile(join(a.project, "two"), "utf8")).toBe("2 from there\n");
}, 60_000);

test("a settle that arrives while the chat is still packed waits its turn", async () => {
  const { a } = await twoClones();
  const here = await computer(a);
  const folder = await chat(a);
  const id = moveId();
  const to = { location: null, name: "there" };
  const packing = here.call("chat.move.pack", { sessionId: SESSION, moveId: id, known: [], to });
  const stayed = { sessionId: SESSION, moveId: id, outcome: "stayed" };
  await Promise.all([packing, here.call("chat.move.settle", stayed)]);
  expect(existsSync(join(folder, "move.json"))).toBe(false);
}, 60_000);

test("a land is taken back also after its time is up", async () => {
  const folders = await twoClones();
  const [a, b] = [await computer(folders.a), await computer(folders.b)];
  await chat(a.project);
  const manifest = await carry(a, b, moveId());
  const sandboxes = new SandboxManager({ project: b.project });
  const host = {
    cwd: b.project,
    profile: b.profile,
    sandboxes: async () => sandboxes,
    deleteSession: async () => undefined,
  };
  const time = new AbortController();
  await expect(
    landPackage(host, manifest, time.signal, () => time.abort(new Error("time is up"))),
  ).rejects.toThrow("time is up");
  expect(await sandboxes.list()).toEqual([]);
  expect(git(b.project, "branch", "--list", "flecten/*")).toBe("");
}, 60_000);

test("a held chat takes no turn, also after a restart", async () => {
  const { a, b } = await twoClones();
  const [here, there] = [await computer(a), await computer(b)];
  await chat(a);
  await move(here, there);
  const restarted = await computer(a, here.profile);

  for (const command of [
    { type: "run" as const, sessionId: SESSION, prompt: "go on" },
    { type: "queue.add" as const, sessionId: SESSION, text: "more", mode: "queue" as const },
  ])
    await expect(restarted.app.session.send(command)).rejects.toMatchObject({
      code: "chat_moved",
    });
}, 60_000);

test("a folder without Git travels both ways without its dependencies and secrets", async () => {
  // Line endings Git converts elsewhere stay as they are in plain files.
  const home = await temp("git-home");
  await writeFile(join(home, ".gitconfig"), "[core]\n\tautocrlf = true\n");
  saveEnv("HOME");
  process.env.HOME = home;
  const plain = "plain\nwindows\r\n";
  const [a, b] = [await computer(await temp("plain")), await computer(await temp("empty"))];
  await writeFile(join(a.project, "notes.txt"), plain);
  await mkdir(join(a.project, "node_modules"));
  await writeFile(join(a.project, "node_modules", "x"), "dep");
  await writeFile(join(a.project, ".env"), "KEY=1\n");
  await chat(a.project);

  const landed = await move(a, b);

  expect(landed.place).toBe("folder");
  expect(await readFile(join(b.project, "notes.txt"), "utf8")).toBe(plain);
  expect(existsSync(join(b.project, ".env"))).toBe(false);
  expect(existsSync(join(b.project, "node_modules"))).toBe(false);
  expect(existsSync(join(a.project, ".git"))).toBe(false);

  await writeFile(join(b.project, "notes.txt"), "from there\n");
  const back = await move(b, a);
  expect(back.place).toBe("returned");
  expect(await readFile(join(a.project, "notes.txt"), "utf8")).toBe("from there\n");
  expect(await readFile(join(a.project, ".env"), "utf8")).toBe("KEY=1\n");
}, 60_000);

test("a merge under way is refused and the chat works on", async () => {
  const { a } = await twoClones();
  const here = await computer(a);
  const folder = await chat(a);
  await writeFile(join(a, ".git", "MERGE_HEAD"), git(a, "rev-parse", "HEAD"));

  await expect(
    here.call("chat.move.pack", {
      sessionId: SESSION,
      moveId: moveId(),
      known: [],
      to: { location: null, name: "there" },
    }),
  ).rejects.toMatchObject({ code: "merge" });
  expect(existsSync(join(folder, "move.json"))).toBe(false);
}, 60_000);
