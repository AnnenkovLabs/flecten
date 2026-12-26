import { afterEach, expect, setDefaultTimeout, test } from "bun:test";
import { existsSync, readFileSync } from "node:fs";
import { writeFile } from "node:fs/promises";
import { join } from "node:path";
import { waitFor } from "../helpers/daemon-client";
import {
  chatId,
  closeComputers,
  git,
  LED,
  pair,
  peerWorkspace,
  stateOf,
} from "../helpers/led-chats";

// Two daemons with real runtimes and several model turns each.
setDefaultTimeout(120_000);
afterEach(closeComputers);

test("a chat starts on the code as it is here, and apply brings its work back", async () => {
  const h = await pair();
  await writeFile(join(h.hub.project, "note.txt"), "not committed\n");
  await writeFile(join(h.hub.project, "new.txt"), "new\n");
  const listed = await h.chats({ operation: "computers" });
  expect(listed).toContain(h.peer.project);

  const started = await h.start("BRIEF:copy");
  expect(started).toContain("uncommitted work included");
  const id = chatId(started);
  await waitFor(() => h.model.wakes().length > 0, 60_000);
  expect(h.model.wakes()[0]).toContain("Copied.");
  // The user's checkout there and here stays as it was.
  expect(existsSync(join(h.peer.project, "seen.txt"))).toBe(false);
  expect(existsSync(join(h.hub.project, "seen.txt"))).toBe(false);
  expect(git(h.hub.project, "status", "--porcelain")).toContain("?? new.txt");

  expect(await h.chats({ operation: "apply", id })).toContain("Applied 1 file(s)");
  expect(readFileSync(join(h.hub.project, "seen.txt"), "utf8")).toBe("not committed\n");
  expect(await h.chats({ operation: "list" })).toContain("On other computers");
});

test("a question there wakes the leader once and answer reaches the chat", async () => {
  const h = await pair();
  const id = chatId(await h.start("BRIEF:ask"));
  await waitFor(() => h.model.wakes().length > 0, 60_000);
  const wake = h.model.wakes()[0] ?? "";
  expect(wake).toContain("Which colour?");
  const questionId = /questionId: ([\w-]+)/.exec(wake)?.[1];
  expect(await h.chats({ operation: "read", id })).toContain("Which colour?");
  expect(h.model.wakes()).toHaveLength(1);
  const answer = [{ id: "c", values: [], customText: "green" }];
  await h.chats({ operation: "answer", id, questionId, answers: answer });
  await waitFor(() => h.model.wakes().length > 1, 60_000);
  expect(h.model.wakes()[1]).toContain("green");
});

test("a computer that drops is heard after it returns, and a stop waits for it", async () => {
  const h = await pair();
  const finishes = chatId(await h.start("BRIEF:wait"));
  await waitFor(() => h.model.requests.some((r) => r.model === LED), 30_000);
  h.proxy.down();
  await waitFor(async () => (await h.chats({ operation: "list" })).includes("(offline)"), 30_000);
  expect(await h.chats({ operation: "send", id: finishes, message: "more" })).toContain(
    "Nothing was sent",
  );
  h.model.release();
  expect(h.model.wakes()).toHaveLength(0);
  h.proxy.up();
  await waitFor(() => h.model.wakes().length === 1, 90_000);
  expect(h.model.wakes()[0]).toContain("Finished the long task.");

  const stopped = chatId(await h.start("BRIEF:ask"));
  await waitFor(() => h.model.wakes().length === 2, 60_000);
  h.proxy.down();
  await waitFor(async () => (await h.chats({ operation: "list" })).includes("(offline)"), 30_000);
  expect(await h.chats({ operation: "stop", id: stopped })).toContain("when it returns");
  h.proxy.up();
  const workspace = await peerWorkspace(h.peer);
  const send = (command: { type: "status"; sessionId: string }) =>
    h.peer.client.send(workspace, command);
  // The chat waits for its answer until the stop arrives.
  await waitFor(async () => {
    const state = await stateOf(send, stopped);
    return !state.running;
  }, 60_000);
});

test("a chat there is never freer than its leader", async () => {
  const h = await pair({ hub: "confirm" });
  const id = chatId(await h.start("BRIEF:copy"));
  const workspace = await peerWorkspace(h.peer);
  // The folder there allows everything; the leader's access asks before a command runs.
  await waitFor(async () => {
    const state = await stateOf((command) => h.peer.client.send(workspace, command), id);
    return state.sessionState.approvals.length > 0;
  }, 60_000);
});

test("nothing starts in a folder that is not trusted there", async () => {
  const h = await pair({ trusted: false });
  expect(await h.start("BRIEF:copy")).toContain("not trusted");
  const reply = await h.peer.client.send((await h.peer.client.open(h.peer.project)).id, {
    type: "chats.led",
    leader: { id: "s_foreign", title: "Foreign", computer: "Elsewhere" },
    chat: `s_${crypto.randomUUID()}`,
    args: { operation: "start", title: "x", brief: "y", model: `test/${LED}` },
  });
  expect(reply).toMatchObject({ ok: false, error: expect.stringContaining("not trusted") });
  expect(h.model.requests.filter((request) => request.model === LED)).toEqual([]);
});
