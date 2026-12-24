import { expect } from "bun:test";
import { execFileSync } from "node:child_process";
import { realpath, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { selectProject, setProjectTrust } from "../../shared/project-index.cjs";
import { RemotePairingSchema } from "../../shared/remote";
import { runtimeCommand } from "../../src/daemon/runtime-process";
import { cleanupDaemons, openSocket, tempDirectory, testDaemon, waitFor } from "./daemon";
import { closers, fakeModel, LEAD, LED, tcpProxy, textOf } from "./led-chats-net";

export { LED, textOf };

// Two daemons with real runtimes, one fake model: a leading chat here, its chats over there.

const home = process.env.HOME;

/** What a test of this harness runs after each case. */
export async function closeComputers() {
  await cleanupDaemons();
  for (const close of closers.splice(0)) await close();
  if (home === undefined) delete process.env.HOME;
  else process.env.HOME = home;
}

const ORIGIN = "https://example.com/team/app.git";

export const git = (cwd: string, ...args: string[]) =>
  execFileSync("git", ["-c", "user.name=t", "-c", "user.email=t@t", ...args], {
    cwd,
    encoding: "utf8",
  });

interface Options {
  hub?: "agent" | "confirm";
  trusted?: boolean;
  /** Of the peer: another one means it has no folder of the leader's project. */
  origin?: string;
  /** Further trusted folders of the peer, with and without Git. */
  folders?: boolean;
}

async function folder(name: string, origin?: string) {
  const path = await realpath(await tempDirectory(`flecten-${name}-project-`));
  await writeFile(join(path, "note.txt"), "committed\n");
  if (origin) {
    git(path, "init", "-q");
    git(path, "remote", "add", "origin", origin);
    git(path, "add", "-A");
    git(path, "commit", "-qm", "initial");
  }
  return path;
}

async function computer(
  name: string,
  model: string,
  mode: "agent" | "confirm",
  options: Options = {},
) {
  const { trusted = true, origin = ORIGIN } = options;
  const profile = await realpath(await tempDirectory(`flecten-${name}-`));
  const project = await folder(name, origin);
  const others = options.folders
    ? { repository: await folder("other", `${ORIGIN}-other`), plain: await folder("plain") }
    : undefined;
  const probe = Bun.serve({ port: 0, hostname: "127.0.0.1", fetch: () => new Response(null) });
  const port = probe.port ?? 0;
  await probe.stop(true);
  await Bun.write(join(profile, "remote/config.json"), JSON.stringify({ enabled: true, port }), {
    createPath: true,
  });
  const size = { context: 128000, output: 1024, reasoning: false };
  const ask = mode === "confirm" ? "ask" : "allow";
  await writeFile(
    join(profile, "flecten.config.json"),
    JSON.stringify({
      useDefaults: false,
      conversation: { enabled: false },
      provider: "test",
      model: LEAD,
      catalog: { autoRefresh: false },
      skills: { sources: [] },
      checkpoints: { shell: false },
      sandbox: { enabled: false },
      permissions: { write: ask, shell: ask },
      providers: {
        test: { protocol: "openai-chat", baseUrl: model, models: { [LEAD]: size, [LED]: size } },
      },
    }),
  );
  selectProject(profile, project);
  if (trusted) setProjectTrust(profile, project, "trusted");
  for (const path of others ? [others.repository, others.plain] : []) {
    selectProject(profile, path);
    setProjectTrust(profile, path, "trusted");
  }
  const env = {
    PATH: process.env.PATH,
    HOME: profile,
    FLECTEN_CONFIG: join(profile, "flecten.config.json"),
    FLECTEN_SANDBOX_HOME: join(profile, "sandboxes"),
    FLECTEN_TELEMETRY: "0",
    FLECTEN_NO_REPO_MAP: "1",
  };
  const started = await testDaemon({ profile, port: 0, env, runtime: runtimeCommand() });
  return { ...started, profile, project, others, port };
}
type Computer = Awaited<ReturnType<typeof computer>>;

/** A hub with one leading chat, and a peer it has added through a proxy. */
export async function pair(options: Options = {}) {
  const model = fakeModel();
  const peer = await computer("peer", model.url, "agent", options);
  const hub = await computer("hub", model.url, options.hub ?? "agent");
  // The daemons run in this process: a folder made on the peer goes into its home, not a real one.
  process.env.HOME = peer.profile;
  const proxy = await tcpProxy(peer.port);
  const workspace = (await hub.client.open(hub.project)).id;
  const socket = await openSocket(hub.daemon.record, workspace);
  const approved = new Set<string>();
  const command = async (type: Record<string, unknown>) =>
    (await hub.client.call("POST", `/v1/workspaces/${workspace}/commands`, type)) as Record<
      string,
      unknown
    >;
  const code = async () => {
    const response = await fetch(`${peer.daemon.record.url}/v1/remote/pairings`, {
      method: "POST",
      headers: { authorization: `Bearer ${peer.daemon.record.token}` },
    });
    return RemotePairingSchema.parse(await response.json()).code;
  };
  const added = await command({
    type: "computers.pair",
    url: `${proxy.url}/pair#code=${await code()}`,
  });
  expect(added).toMatchObject({ ok: true, computer: { status: "online" } });
  const there = added.computer as { id: string; name: string };
  await waitFor(async () => {
    const reply = await command({ type: "computers.projects" });
    return textOf(reply).includes(JSON.stringify(peer.project));
  }, 20_000);
  const lead = `s_${crypto.randomUUID()}`;
  let calls = 0;
  /** The leading chat calls `chats` once; answers what the tool said. */
  const chats = async (args: Record<string, unknown>, session = lead) => {
    calls += 1;
    const marker = `n${calls}-${session}`;
    say(marker, args, session);
    let output = "";
    await waitFor(() => {
      // The hub asks the user before its own tools in confirm mode.
      for (const { message } of socket.frames) {
        const approval = (message.approval ?? {}) as { id?: string };
        if (message.type !== "approval.requested" || !approval.id || approved.has(approval.id))
          continue;
        approved.add(approval.id);
        socket.send({
          type: "approval.respond",
          sessionId: message.sessionId,
          id: approval.id,
          decision: "allow_once",
        });
      }
      for (const request of model.requests) {
        const at = request.messages.findLastIndex((m) => textOf(m).includes(marker));
        if (request.model !== LEAD || at < 0) continue;
        const tool = request.messages.slice(at).find((m) => m.role === "tool");
        if (tool) output = String(tool.content);
      }
      return output !== "";
    }, 60_000);
    await idle(session);
    return output;
  };
  /** Sends the prompt that makes the chat call `chats`, without waiting for anything. */
  const say = (marker: string, args: Record<string, unknown>, session = lead) =>
    socket.send({
      type: "run",
      sessionId: session,
      prompt: `${marker} CALL ${JSON.stringify(args)}`,
    });
  const stop = (session = lead) => socket.send({ type: "stop", sessionId: session });
  const idle = async (session: string) => {
    await waitFor(async () => !(await stateOf(command, session)).running, 30_000);
  };
  const startArgs = (brief: string, extra: Record<string, unknown> = {}) => ({
    operation: "start",
    computer: there.name,
    title: "Over there",
    brief,
    model: `test/${LED}`,
    ...extra,
  });
  const start = (brief: string, extra: Record<string, unknown> = {}, session = lead) =>
    chats(startArgs(brief, extra), session);
  return {
    model,
    peer,
    hub,
    proxy,
    there,
    lead,
    command,
    chats,
    say,
    stop,
    idle,
    start,
    startArgs,
  };
}

export const chatId = (output: string) => {
  const at = output.indexOf("s_");
  return output.slice(at, at + 38);
};

export async function stateOf(
  send: (command: { type: "status"; sessionId: string }) => Promise<Record<string, unknown>>,
  sessionId: string,
) {
  const reply = await send({ type: "status", sessionId });
  return reply.state as { running: boolean; sessionState: { approvals: unknown[] } };
}

export const peerWorkspace = async (peer: Computer) => {
  const found = (await peer.client.workspaces()).find((entry) => entry.cwd === peer.project);
  if (!found) throw new Error("the peer did not open the folder");
  return found.id;
};

/** Whether the chat over there still runs. */
export async function runsThere(peer: Computer, chat: string) {
  const workspace = await peerWorkspace(peer);
  const state = await stateOf((command) => peer.client.send(workspace, command), chat);
  return state.running;
}
