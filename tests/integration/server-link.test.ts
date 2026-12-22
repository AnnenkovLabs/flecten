import { afterEach, expect, test } from "bun:test";
import { existsSync } from "node:fs";
import { mkdir, readdir, readFile, realpath } from "node:fs/promises";
import { join } from "node:path";
import { selectProject } from "../../shared/project-index.cjs";
import { RemotePairingSchema } from "../../shared/remote";
import { serverHandlers } from "../../src/app/server-commands";
import { createAppService } from "../../src/app/service";
import type { AppService } from "../../src/app/service-types";
import type { DaemonClient } from "../../src/daemon/client";
import { DaemonError } from "../../src/daemon/problem";
import { migrateLines } from "../../src/server/migrate";
import { cleanupDaemons, openSocket, tempDirectory, testDaemon, waitFor } from "../helpers/daemon";
import { scriptedProvider } from "../helpers/fake-provider";

afterEach(cleanupDaemons);

const ENV = { PATH: process.env.PATH, FLECTEN_TELEMETRY: "0", FLECTEN_NO_REPO_MAP: "1" };

async function freePort() {
  const probe = Bun.serve({ port: 0, hostname: "127.0.0.1", fetch: () => new Response(null) });
  const port = probe.port;
  await probe.stop(true);
  return port;
}

/** A `--server` daemon with a pairing code, and a function that starts a normal daemon on a fresh profile. */
async function start(files: Record<string, string> = {}) {
  const serverProfile = await tempDirectory("flecten-server-");
  const localProfile = await tempDirectory("flecten-computer-");
  const project = await realpath(await tempDirectory("flecten-shared-"));
  const port = await freePort();
  const url = `http://127.0.0.1:${port}`;
  await Bun.write(
    join(serverProfile, "remote/config.json"),
    JSON.stringify({ enabled: true, port }),
    {
      createPath: true,
    },
  );
  await mkdir(join(serverProfile, "lines"), { recursive: true });
  for (const [name, text] of Object.entries(files))
    await Bun.write(join(localProfile, name), text, { createPath: true });
  selectProject(localProfile, project);
  const options = {
    port: 0,
    server: true,
    env: { ...ENV, HOME: serverProfile, FLECTEN_SERVER_URL: url },
  };
  const server = await testDaemon({ ...options, profile: serverProfile });
  const bearer = { authorization: `Bearer ${server.daemon.record.token}` };
  const { code } = RemotePairingSchema.parse(
    await (
      await fetch(`${server.daemon.record.url}/v1/remote/pairings`, {
        method: "POST",
        headers: bearer,
      })
    ).json(),
  );
  const local = async () => {
    const started = await testDaemon({
      profile: localProfile,
      port: 0,
      env: { ...ENV, HOME: localProfile },
    });
    const api = (method: string, path: string, body?: unknown) =>
      (started.client as DaemonClient).call(method, path, body);
    return { ...started, api };
  };
  return { server, serverProfile, localProfile, project, url, code, local };
}

/** `start`, with the computer linked and sharing one project, and a Lines runtime on the server. */
async function pair() {
  const { server, serverProfile, project, url, code, local } = await start();
  let computer = await local();
  await computer.api("POST", "/v1/link", { url, code });
  await computer.api("PUT", "/v1/link/shared", { paths: [project] });
  const online = () =>
    waitFor(
      async () =>
        ((await computer.api("GET", "/v1/link")) as { status: string }).status === "online",
    );
  await online();
  const lines = join(serverProfile, "lines");
  const previous = {
    FLECTEN_PROFILE: process.env.FLECTEN_PROFILE,
    FLECTEN_LINES: process.env.FLECTEN_LINES,
  };
  process.env.FLECTEN_PROFILE = serverProfile;
  process.env.FLECTEN_LINES = "1";
  const model = scriptedProvider([]);
  const app = await createAppService(lines, null, undefined, model);
  const runtime = app.lines;
  if (!runtime) throw new Error("Missing Lines workspace");
  const home = (await server.client.workspaces()).find((workspace) => workspace.lines);
  if (!home) throw new Error("Missing the Lines home of the server");
  const echoes = await openSocket(server.daemon.record, home.id);
  const woken = () =>
    echoes.frames
      .filter((f) => f.message.type === "lines.echo")
      .map((f) => f.message.event as Record<string, unknown>);
  return {
    server,
    project,
    url,
    runtime,
    line: runtime.first,
    woken,
    reconnect: async () => {
      await computer.daemon.stop();
      computer = await local();
      await online();
    },
    stopComputer: () => computer.daemon.stop(),
    dispose: async () => {
      await app.dispose();
      for (const [name, value] of Object.entries(previous)) {
        if (value === undefined) delete process.env[name];
        else process.env[name] = value;
      }
    },
  };
}

test("a line on the server delegates to the linked computer and its finish wakes the line", async () => {
  const fixture = await pair();
  try {
    const { sessionId } = await fixture.line.tasks.delegate(
      { project: fixture.project, title: "List files", brief: "List files", sandbox: false },
      fixture.line.signal,
    );
    await waitFor(() =>
      fixture.woken().some((e) => e.sessionId === sessionId && e.state === "finished"),
    );
    expect(fixture.line.book.tasks[0]).toMatchObject({
      project: fixture.project,
      state: "running",
    });
  } finally {
    await fixture.dispose();
  }
}, 30000);

test("a task for an offline computer is queued and runs when it reconnects", async () => {
  const fixture = await pair();
  try {
    await fixture.stopComputer();
    await waitFor(async () => {
      const state = (await fixture.server.client.call("GET", "/v1/server")) as {
        computers: { online: boolean }[];
      };
      return state.computers[0]?.online === false;
    });
    const queued = await fixture.line.tasks.delegate(
      { project: fixture.project, title: "Later", brief: "Later", sandbox: false },
      fixture.line.signal,
    );
    const { threadId, sessionId } = queued;
    if (!threadId) throw new Error("Missing thread");
    expect(queued).toMatchObject({
      state: "queued",
      reason: expect.stringContaining("Waiting for"),
    });
    expect(fixture.line.book.thread(threadId).notes).toContain("Waiting for");
    await fixture.reconnect();
    // The daemon tells the Lines home that the computer is online; the runtime of the home relays it.
    await waitFor(() => fixture.woken().some((e) => e.kind === "link" && e.online === true));
    await fixture.runtime.relay({ kind: "link", online: true });
    const task = fixture.line.book.tasks.find((t) => t.threadId === threadId);
    await waitFor(() => task?.state === "running");
    expect(task?.sessionId).not.toBe(sessionId);
    await waitFor(() =>
      fixture.woken().some((e) => e.sessionId === task?.sessionId && e.state === "finished"),
    );
  } finally {
    await fixture.dispose();
  }
}, 30000);

test("a call outside the allowed list is refused by the computer", async () => {
  const fixture = await pair();
  try {
    await expect(
      fixture.server.client.call("POST", "/v1/server/calls", {
        project: fixture.project,
        command: { type: "files.write", path: "x", content: "x" },
      }),
    ).rejects.toThrow("Not allowed");
  } finally {
    await fixture.dispose();
  }
}, 30000);

const reasonOf = (error: unknown) => (error instanceof DaemonError ? error.reason : undefined);

test("link.connect fails with a stable code for a wrong code, a dead address and a plain http address", async () => {
  const { url, local, localProfile } = await start();
  const computer = await local();
  const connect = (address: string, code: string) =>
    computer.api("POST", "/v1/link", { url: address, code }).catch((error: unknown) => error);
  expect(reasonOf(await connect(url, "000000"))).toBe("bad_code");
  expect(reasonOf(await connect("http://127.0.0.1:1", "000000"))).toBe("unreachable");
  expect(reasonOf(await connect("http://example.com", "000000"))).toBe("bad_address");
  // The handler of the desktop keeps the code on its way to the UI.
  const previous = process.env.FLECTEN_PROFILE;
  process.env.FLECTEN_PROFILE = localProfile;
  try {
    const handlers = serverHandlers({} as AppService);
    const refused = await Promise.resolve(
      handlers["link.connect"]({ type: "link.connect", url, code: "000000" }),
    ).catch((error: unknown) => error);
    expect(reasonOf(refused)).toBe("bad_code");
  } finally {
    if (previous === undefined) delete process.env.FLECTEN_PROFILE;
    else process.env.FLECTEN_PROFILE = previous;
  }
  expect(await computer.api("GET", "/v1/link")).toMatchObject({ status: "none" });
}, 30000);

const LINES = {
  "lines/notes.md": "Notes \u2014 \u00e9\u4e2d\n",
  "lines/line-1/journal.jsonl": `${'{"text":"line"}\n'.repeat(90_000)}`,
  "atlas/lines/page.md": "# Page\n",
};

async function migrate(computer: { api(m: string, p: string, b?: unknown): Promise<unknown> }) {
  await waitFor(
    async () => ((await computer.api("GET", "/v1/link")) as { status: string }).status === "online",
  );
  return computer.api("POST", "/v1/link/migrate", {});
}

test("migrating moves the lines once the server confirmed them and keeps a backup", async () => {
  const { server, serverProfile, localProfile, url, code, local } = await start(LINES);
  const computer = await local();
  await computer.api("POST", "/v1/link", { url, code });
  await migrate(computer);
  for (const [name, text] of Object.entries(LINES))
    expect(await readFile(join(serverProfile, name), "utf8")).toBe(text);
  expect(existsSync(join(localProfile, "lines"))).toBe(false);
  const names = await readdir(localProfile);
  const backup = names.find((name) => name.startsWith("lines.moved-"));
  expect(backup).toBeDefined();
  expect(await readFile(join(localProfile, `${backup}/notes.md`), "utf8")).toBe(
    LINES["lines/notes.md"],
  );
  // What the server had before stays beside the new folder, and nothing is left half done.
  expect(
    (await readdir(serverProfile)).some((name) => name.startsWith("lines.before-import-")),
  ).toBe(true);
  expect(existsSync(join(serverProfile, "import-staging"))).toBe(false);
  const state = (await server.client.call("GET", "/v1/server")) as { migratedAt: string | null };
  expect(state.migratedAt).not.toBeNull();
}, 60000);

test("a move that breaks midway leaves the local lines working and can be repeated", async () => {
  const { server, serverProfile, localProfile, url, code, local } = await start(LINES);
  // Not valid UTF-8: it cannot arrive unchanged, so the server's check must stop the move.
  await Bun.write(join(localProfile, "lines/bad.bin"), new Uint8Array([0xff, 0xfe, 0x41]));
  const computer = await local();
  await computer.api("POST", "/v1/link", { url, code });
  await expect(migrate(computer)).rejects.toThrow("did not arrive intact");
  expect(existsSync(join(localProfile, "lines/notes.md"))).toBe(true);
  expect((await readdir(localProfile)).some((name) => name.startsWith("lines.moved-"))).toBe(false);
  expect(existsSync(join(serverProfile, "import-staging"))).toBe(false);
  expect(existsSync(join(serverProfile, "lines/notes.md"))).toBe(false);
  const state = (await server.client.call("GET", "/v1/server")) as { migratedAt: string | null };
  expect(state.migratedAt).toBeNull();
  // The server is not stuck: without the bad file the same move succeeds.
  await Bun.file(join(localProfile, "lines/bad.bin")).delete();
  await migrate(computer);
  expect(await readFile(join(serverProfile, "lines/notes.md"), "utf8")).toBe(
    LINES["lines/notes.md"],
  );
}, 60000);

test("a send that fails in the middle leaves the local folder untouched", async () => {
  const profile = await tempDirectory("flecten-migrate-");
  for (const [name, text] of Object.entries(LINES)) await Bun.write(join(profile, name), text);
  let calls = 0;
  await expect(
    migrateLines(profile, async () => {
      calls += 1;
      if (calls === 2) throw new Error("link dropped");
      return {};
    }),
  ).rejects.toThrow("link dropped");
  expect(calls).toBe(2);
  expect(await readFile(join(profile, "lines/notes.md"), "utf8")).toBe(LINES["lines/notes.md"]);
  expect((await readdir(profile)).some((name) => name.startsWith("lines.moved-"))).toBe(false);
});
