import { afterEach, expect, setDefaultTimeout, test } from "bun:test";
import { existsSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { writeFile } from "node:fs/promises";
import { join } from "node:path";
import { DAEMON_RECORD_FILE } from "../../shared/daemon-protocol.cjs";
import { waitFor } from "../helpers/daemon-client";
import {
  chatId,
  closeComputers,
  git,
  LED,
  pair,
  peerWorkspace,
  runsThere,
} from "../helpers/led-chats";

// Two daemons with real runtimes and several model turns each.
setDefaultTimeout(180_000);
afterEach(closeComputers);

type Pair = Awaited<ReturnType<typeof pair>>;

const refs = (folder: string) => git(folder, "for-each-ref", "refs/flecten/chats").trim();
const names = (path: string) => (existsSync(path) ? readdirSync(path) : []);
/** Chats and sandboxes a folder there still has. */
const left = (folder: string) => [
  ...names(join(folder, ".flecten/sessions")).filter((name) => name.startsWith("s_")),
  ...git(folder, "branch", "--list", "flecten/*").split("\n").filter(Boolean),
];
const entries = (h: Pair): unknown[] => {
  const path = join(h.hub.profile, "computers/led.json");
  return existsSync(path) ? JSON.parse(readFileSync(path, "utf8")).chats : [];
};
const offline = (h: Pair) =>
  waitFor(async () => (await h.chats({ operation: "list" })).includes("(offline)"), 30_000);

test("stopping the leader stops its chats there, also once their computer is back", async () => {
  const h = await pair();
  const first = chatId(await h.start("BRIEF:ask"));
  await waitFor(() => h.model.wakes().length === 1, 60_000);
  expect(await runsThere(h.peer, first)).toBe(true);
  h.stop();
  await waitFor(async () => !(await runsThere(h.peer, first)), 30_000);

  const second = chatId(await h.start("BRIEF:ask"));
  await waitFor(() => h.model.wakes().length === 2, 60_000);
  h.proxy.down();
  await offline(h);
  h.stop();
  expect(await runsThere(h.peer, second)).toBe(true);
  h.proxy.up();
  await waitFor(async () => !(await runsThere(h.peer, second)), 60_000);
  // A stopped leader is not woken by what it stopped.
  await Bun.sleep(500);
  expect(h.model.wakes()).toHaveLength(2);
});

test("a removed computer tells the leader once and its chats are forgotten", async () => {
  const h = await pair();
  const id = chatId(await h.start("BRIEF:ask"));
  await waitFor(() => h.model.wakes().length === 1, 60_000);
  expect(refs(h.hub.project)).toContain(id);
  expect(await h.command({ type: "computers.remove", id: h.there.id })).toMatchObject({ ok: true });
  await waitFor(() => h.model.wakes().length === 2, 30_000);
  expect(h.model.wakes()[1]).toContain("removed");
  expect(h.model.wakes()[1]).toContain(id);
  await waitFor(() => entries(h).length === 0 && refs(h.hub.project) === "", 10_000);
  await Bun.sleep(500);
  expect(h.model.wakes()).toHaveLength(2);
});

test("a leader in its own worktree starts from it and applies there", async () => {
  const h = await pair();
  const made = await h.command({ type: "sandboxes.create" });
  const leader = String(made.sessionId);
  const worktree = (made.sandbox as { path: string }).path;
  await writeFile(join(worktree, "note.txt"), "only in the worktree\n");
  const id = chatId(await h.start("BRIEF:copy", {}, leader));
  await waitFor(() => h.model.wakes().length === 1, 60_000);
  expect(await h.chats({ operation: "apply", id }, leader)).toContain("Applied 1 file(s)");
  expect(readFileSync(join(worktree, "seen.txt"), "utf8")).toBe("only in the worktree\n");
  expect(existsSync(join(h.hub.project, "seen.txt"))).toBe(false);

  // The sandbox removed over there: the commit kept here for it goes. Noticed when the leader looks.
  expect(refs(h.hub.project)).toContain(id);
  const workspace = await peerWorkspace(h.peer);
  const listed = await h.peer.client.send(workspace, { type: "sandboxes.list" });
  const [sandbox] = listed.sandboxes as { id: string }[];
  const remove = { type: "sandboxes.remove", id: sandbox?.id, force: true };
  expect(await h.peer.client.send(workspace, remove)).toMatchObject({ ok: true, removed: true });
  await h.chats({ operation: "list" }, leader);
  await waitFor(() => refs(h.hub.project) === "", 30_000);
  expect(entries(h)).toHaveLength(1);
  // The chat deleted over there: forgotten here.
  await h.peer.client.send(workspace, { type: "sessions.delete", id, confirm: true });
  await h.chats({ operation: "list" }, leader);
  await waitFor(() => entries(h).length === 0, 30_000);
});

/**
 * Stops the leader while the daemon works on a step of the next start, so the run ends with that
 * step under way. A step is an op of the daemon route or a command it carries. A runtime reads the
 * address of its daemon at every call, so an address written there sees and delays its requests.
 */
function watchSteps(h: Pair) {
  let armed: string | undefined;
  let busy = 0;
  let last = Date.now();
  const proxy = Bun.serve({
    port: 0,
    hostname: "127.0.0.1",
    idleTimeout: 0,
    async fetch(request) {
      const { pathname } = new URL(request.url);
      const body = await request.text();
      // The daemon answers only requests that name it.
      request.headers.delete("host");
      const forward = () =>
        fetch(`${h.hub.record.url}${pathname}`, {
          method: request.method,
          headers: request.headers,
          body,
          signal: request.signal,
        });
      if (pathname !== "/v1/computers/led") return forward();
      const { op, command } = JSON.parse(body) as { op: string; command?: { type: string } };
      busy += 1;
      try {
        const answer = forward();
        if ((command?.type ?? op) === armed) {
          armed = undefined;
          h.stop();
          await answer.catch(() => undefined);
          await Bun.sleep(200);
        }
        return await answer;
      } finally {
        busy -= 1;
        last = Date.now();
      }
    },
  });
  const record = join(h.hub.profile, DAEMON_RECORD_FILE);
  writeFileSync(record, JSON.stringify({ ...h.hub.record, url: proxy.url.origin }));
  return {
    abortAt(step: string) {
      armed = step;
    },
    /** The step was reached and nothing of the start asks the daemon any more. */
    quiet: () => armed === undefined && busy === 0 && Date.now() - last > 1500,
    close() {
      writeFileSync(record, JSON.stringify(h.hub.record));
      return proxy.stop(true);
    },
  };
}

const STEPS = [
  "computers",
  "folder",
  "record",
  "chat.move.known",
  "transfer",
  "code.land",
  "chats.led",
];

/** Starts, aborts at each step and expects nothing left on either side. */
async function abortEverywhere(h: Pair, steps: readonly string[], clean: () => boolean) {
  const watched = watchSteps(h);
  for (const step of steps) {
    watched.abortAt(step);
    h.say(`abort-${step}`, h.startArgs("BRIEF:copy"));
    await waitFor(watched.quiet, 60_000);
    await h.idle(h.lead);
    const state = { step, entries: entries(h), refs: refs(h.hub.project), clean: clean() };
    expect(state).toEqual({ step, entries: [], refs: "", clean: true });
  }
  await watched.close();
}

test("an aborted start leaves neither chat, sandbox nor the folder made for it", async () => {
  const h = await pair({ origin: "https://example.com/team/elsewhere.git" });
  const made = join(h.peer.profile, "Flecten");
  await abortEverywhere(h, STEPS, () => names(made).length === 0);
  // The next one makes the folder again, at the same path, and works.
  const id = chatId(await h.start("BRIEF:copy"));
  await waitFor(() => h.model.wakes().length === 1, 60_000);
  expect(names(made)).toHaveLength(1);
  expect(await h.chats({ operation: "apply", id })).toContain("Applied 1 file(s)");
});

test("an aborted start leaves no chat and no sandbox in a folder that was there", async () => {
  const h = await pair();
  const steps = STEPS.filter((step) => step !== "folder");
  await abortEverywhere(h, steps, () => left(h.peer.project).length === 0);
  expect(existsSync(join(h.peer.project, "note.txt"))).toBe(true);
});

test("folder starts in another project there, with Git in a sandbox and without in place", async () => {
  const h = await pair({ folders: true });
  const { repository, plain } = h.peer.others ?? { repository: "", plain: "" };
  expect(await h.start("BRIEF:copy", { folder: "/nowhere" })).toContain("is not a folder of");

  const sandboxed = await h.start("BRIEF:copy", { folder: repository });
  expect(sandboxed).toContain("None of your files went there");
  await waitFor(() => h.model.wakes().length === 1, 60_000);
  expect(left(repository).some((name) => name.includes("flecten/"))).toBe(true);
  expect(existsSync(join(repository, "seen.txt"))).toBe(false);
  expect(await h.chats({ operation: "apply", id: chatId(sandboxed) })).toContain(
    "Nothing can be brought back",
  );

  const inPlace = await h.start("BRIEF:copy", { folder: plain });
  expect(inPlace).toContain("It works in the folder itself");
  await waitFor(() => h.model.wakes().length === 2, 60_000);
  expect(readFileSync(join(plain, "seen.txt"), "utf8")).toBe("committed\n");
  expect(h.model.requests.some((request) => request.model === LED)).toBe(true);
});
