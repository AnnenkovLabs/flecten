import { expect, test } from "bun:test";
import { existsSync } from "node:fs";
import { mkdir, readFile, rm, writeFile } from "node:fs/promises";
import { basename, join } from "node:path";
import { readProjectIndex } from "../../shared/project-index.cjs";
import { makeFolder } from "../../src/computers/move-peer";
import { movesDir } from "../../src/move/folder";
import { carry, chat, computer, git, isolate, move, moveId, SESSION, temp } from "../helpers/move";

isolate();

const read = (folder: string, name: string) => readFile(join(folder, name), "utf8");
const events = (folder: string) => join(folder, ".flecten", "sessions", SESSION, "events.jsonl");

/** What the daemon does for a chat without a folder there: makes one, then sends the chat. */
async function intoNewFolder(project: string) {
  const a = await computer(project);
  const profile = await temp("profile");
  const home = process.env.HOME;
  process.env.HOME = await temp("people");
  const id = moveId();
  const top = await makeFolder(profile, id, project).finally(() => {
    if (home === undefined) delete process.env.HOME;
    else process.env.HOME = home;
  });
  const b = await computer(top, profile);
  return {
    a,
    b,
    top,
    send: async () => {
      const manifest = await carry(a, b, id);
      const reply = await b.call<{ landed: { cwd: string; folder: string } }>("chat.move.land", {
        manifest,
      });
      await a.call("chat.move.settle", { sessionId: SESSION, moveId: id, outcome: "left" });
      await rm(movesDir(profile, id), { recursive: true, force: true });
      return reply.landed;
    },
  };
}

test("a project in a subfolder arrives as that subfolder of the new repository", async () => {
  const repository = await temp("a");
  git(repository, "init", "-q", "-b", "main");
  const project = join(repository, "packages", "app");
  await mkdir(project, { recursive: true });
  await writeFile(join(repository, "top"), "top\n");
  await writeFile(join(project, "code"), "1\n");
  git(repository, "add", "-A");
  git(repository, "commit", "-qm", "first");
  await chat(project);
  const { a, b, top, send } = await intoNewFolder(project);

  const landed = await send();

  const there = join(top, "packages", "app");
  expect(landed).toMatchObject({ cwd: there, folder: there });
  expect(await read(top, "top")).toBe("top\n");
  expect(existsSync(events(there))).toBe(true);
  expect(existsSync(events(top))).toBe(false);
  expect(readProjectIndex(b.profile).projects).toEqual([
    { path: there, name: "app", trust: "trusted" },
  ]);

  const opened = await computer(there, b.profile);
  await writeFile(join(there, "code"), "2\n");
  const back = await move(opened, a);
  expect(back).toMatchObject({ place: "returned", folder: project });
  expect(await read(project, "code")).toBe("2\n");
}, 60_000);

test("a SHA-256 repository arrives in a folder made for it", async () => {
  const project = await temp("a");
  git(project, "init", "-q", "-b", "main", "--object-format=sha256");
  await writeFile(join(project, "code"), "1\n");
  git(project, "add", "-A");
  git(project, "commit", "-qm", "first");
  await chat(project);
  const { send, top } = await intoNewFolder(project);

  const landed = await send();

  expect(landed.folder).toBe(top);
  expect(git(top, "rev-parse", "--show-object-format").trim()).toBe("sha256");
  expect(await read(top, "code")).toBe("1\n");
}, 60_000);

test("a repository without a commit comes back into itself", async () => {
  const [a, b] = [await computer(await temp("unborn")), await computer(await temp("empty"))];
  git(a.project, "init", "-q", "-b", "main");
  await writeFile(join(a.project, "staged"), "s\n");
  git(a.project, "add", "staged");
  await chat(a.project);

  await move(a, b);
  expect(git(b.project, "status", "--porcelain", "--", "staged")).toBe("A  staged\n");
  const back = await move(b, a);

  expect(back).toMatchObject({ place: "returned", folder: a.project });
  expect(git(a.project, "symbolic-ref", "--short", "HEAD").trim()).toBe("main");
  expect(git(a.project, "status", "--porcelain", "--", "staged")).toBe("A  staged\n");
}, 60_000);

/** A folder without Git whose chat is over there, in a repository that was made for it. */
async function away() {
  const [a, b] = [await computer(await temp("plain")), await computer(await temp("empty"))];
  await writeFile(join(a.project, "notes"), "one\n");
  await writeFile(join(a.project, "old"), "old\n");
  await chat(a.project);
  await move(a, b);
  return { a, b };
}

test("commits made over there arrive in the unchanged folder, and in it again", async () => {
  const { a, b } = await away();
  await writeFile(join(b.project, "notes"), "committed\n");
  git(b.project, "checkout", "-qb", "work");
  git(b.project, "add", "-A", "--", "notes", "old");
  git(b.project, "commit", "-qm", "there");
  await rm(join(b.project, "old"));

  expect(await move(b, a)).toMatchObject({ place: "returned", folder: a.project });
  expect(await read(a.project, "notes")).toBe("committed\n");
  expect(existsSync(join(a.project, "old"))).toBe(false);
  expect(existsSync(join(a.project, ".git"))).toBe(false);

  await writeFile(join(a.project, "notes"), "here\n");
  const again = await move(a, b);
  expect(again).toMatchObject({ place: "returned", folder: b.project });
  expect(await read(b.project, "notes")).toBe("here\n");
  expect(git(b.project, "log", "--format=%s").split("\n")[0]).toBe("there");
}, 60_000);

test("a folder without Git that was emptied over there is emptied here", async () => {
  const { a, b } = await away();
  await rm(join(b.project, "notes"));
  await rm(join(b.project, "old"));

  expect(await move(b, a)).toMatchObject({ place: "returned" });
  expect(existsSync(join(a.project, "notes"))).toBe(false);
  expect(await move(a, b)).toMatchObject({ place: "returned" });
  expect(existsSync(join(b.project, "notes"))).toBe(false);
}, 60_000);

test("a folder without Git that changed meanwhile stays, and the chat lands next to it", async () => {
  const { a, b } = await away();
  await writeFile(join(b.project, "notes"), "from there\n");
  git(b.project, "add", "-A", "--", "notes", "old");
  git(b.project, "commit", "-qm", "there");
  await writeFile(join(a.project, "notes"), "edited here\n");
  await mkdir(`${a.project}-2`);

  const landed = await move(b, a);

  const next = `${a.project}-3`;
  expect(landed).toMatchObject({ place: "folder", cwd: next, folder: next });
  expect(await read(next, "notes")).toBe("from there\n");
  expect(await read(next, "old")).toBe("old\n");
  expect(git(next, "log", "--format=%s").split("\n")[0]).toBe("there");
  expect(await read(a.project, "notes")).toBe("edited here\n");
  expect(existsSync(events(next))).toBe(true);
  expect(readProjectIndex(a.profile).projects).toContainEqual(
    expect.objectContaining({ path: next, name: basename(next), trust: "trusted" }),
  );
  await rm(`${a.project}-2`, { recursive: true });
  await rm(next, { recursive: true });
}, 60_000);
