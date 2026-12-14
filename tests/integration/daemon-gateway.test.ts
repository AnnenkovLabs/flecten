import { afterEach, describe, expect, test } from "bun:test";
import { existsSync, statSync } from "node:fs";
import { rm, writeFile } from "node:fs/promises";
import { join } from "node:path";
import {
  DAEMON_LOCK_FILE,
  DAEMON_PROTOCOL_VERSION,
  type DaemonRecord,
  daemonRecordPath,
  readDaemonRecord,
} from "../../shared/daemon-protocol.cjs";
import { locateDaemon } from "../../src/daemon/client";
import { DaemonRunningError, startDaemon } from "../../src/daemon/daemon";
import { DaemonError } from "../../src/daemon/problem";
import {
  cleanupDaemons,
  FAKE_RUNTIME,
  openSocket,
  runningWorkspace,
  tempDirectory,
  testDaemon,
} from "../helpers/daemon";

afterEach(cleanupDaemons);

interface Answer {
  status: number;
  code: unknown;
  headers: Headers;
}

/** One raw request; `headers` replace the defaults so a test can leave the token out. */
async function ask(
  record: DaemonRecord,
  path: string,
  init: { method?: string; headers?: Record<string, string>; body?: string } = {},
): Promise<Answer> {
  const response = await fetch(`${record.url}${path}`, {
    method: init.method ?? "GET",
    headers: init.headers ?? { authorization: `Bearer ${record.token}` },
    ...(init.body === undefined ? {} : { body: init.body }),
  });
  const body = (await response.json().catch(() => ({}))) as { code?: unknown };
  return { status: response.status, code: body.code, headers: response.headers };
}

function post(record: DaemonRecord, body: string, type = "application/json") {
  return {
    method: "POST",
    body,
    headers: { authorization: `Bearer ${record.token}`, "content-type": type },
  };
}

async function refusal(action: Promise<unknown>): Promise<[number, string]> {
  const error = await action.then(
    () => undefined,
    (thrown: unknown) => thrown,
  );
  if (!(error instanceof DaemonError)) throw new Error("expected the daemon to refuse");
  return [error.status, error.code];
}

describe("discovery", () => {
  test("publishes a private loopback record and removes it with the lock on stop", async () => {
    const { daemon, profile } = await testDaemon();
    const path = daemonRecordPath(profile);
    expect(readDaemonRecord(profile)).toEqual(daemon.record);
    expect(daemon.record.url.startsWith("http://127.0.0.1:")).toBe(true);
    expect(daemon.record.token).toHaveLength(64);
    expect(daemon.record.pid).toBe(process.pid);
    if (process.platform !== "win32") expect(statSync(path).mode & 0o777).toBe(0o600);

    await daemon.stop();
    await daemon.stopped;
    expect(existsSync(path)).toBe(false);
    expect(existsSync(join(profile, DAEMON_LOCK_FILE))).toBe(false);
    expect(await locateDaemon(profile)).toBeNull();
  });

  test("serves one daemon per profile and a new token on every start", async () => {
    const first = await testDaemon();
    const again = startDaemon({ profile: first.profile, runtime: FAKE_RUNTIME });
    await expect(again).rejects.toBeInstanceOf(DaemonRunningError);
    expect(readDaemonRecord(first.profile)).toEqual(first.daemon.record);

    await first.daemon.stop();
    const second = await testDaemon({ profile: first.profile });
    expect(second.daemon.record.token).not.toBe(first.daemon.record.token);
    expect(second.daemon.record.epoch).not.toBe(first.daemon.record.epoch);
  });

  test("locates a live daemon and says what it speaks", async () => {
    const { daemon, profile } = await testDaemon({ owned: true });
    const located = await locateDaemon(profile);
    expect(located?.record).toEqual(daemon.record);
    expect(located?.hello).toMatchObject({
      name: "flectend",
      protocolVersion: DAEMON_PROTOCOL_VERSION,
      epoch: daemon.record.epoch,
      owned: true,
      retain: "clients",
      capabilities: { transports: ["http", "sse", "websocket"], resume: true },
    });
    expect(await locateDaemon(await tempDirectory("flecten-no-daemon-"))).toBeNull();
  });

  test("starts with a workspace when asked to open one", async () => {
    const cwd = await tempDirectory("flecten-daemon-open-");
    const { client } = await testDaemon({ open: { cwd, projectless: true } });
    const [workspace] = await client.workspaces();
    expect(workspace).toMatchObject({ projectless: true });
    expect((await client.open(cwd, true)).id).toBe(workspace?.id ?? "");
  });
});

describe("request guard", () => {
  test("restart requires authentication, idle workspaces and the original host identity", async () => {
    const next: Array<{ cwd: string; projectless?: boolean | undefined }> = [];
    const { daemon, client } = await testDaemon({
      retain: "always",
      onRestart: (folders) => next.push(...folders),
    });
    const { record } = daemon;
    const path = "/v1/restart";
    expect((await ask(record, path, { method: "POST", headers: {} })).status).toBe(401);
    const page = await ask(record, path, {
      method: "POST",
      headers: { authorization: `Bearer ${record.token}`, origin: "https://example.com" },
    });
    expect(page.status).toBe(403);
    expect((await ask(record, path)).status).toBe(405);
    const first = await runningWorkspace(client, await tempDirectory("flecten-restart-first-"));
    const second = await runningWorkspace(
      client,
      await tempDirectory("flecten-restart-busy-"),
      true,
    );
    const socket = await openSocket(record, first.id);
    const flag = join(second.cwd, "busy.flag");
    await writeFile(flag, "");
    expect(await refusal(client.restart())).toEqual([409, "command_refused"]);
    expect(next).toHaveLength(0);
    for (const item of [first, second])
      expect(await client.send(item.id, { type: "status" })).toMatchObject({ ok: true });
    await rm(flag);
    await client.restart();
    expect(await socket.closed).toBe(1012);
    await daemon.stopped;
    expect(next).toEqual([
      { cwd: first.cwd, projectless: false },
      { cwd: second.cwd, projectless: true },
    ]);
  });

  test("refuses before routing unless host, origin and token all pass", async () => {
    const { daemon } = await testDaemon();
    const { record } = daemon;
    const bearer = { authorization: `Bearer ${record.token}` };
    const port = new URL(record.url).port;

    const anonymous = await ask(record, "/v1/hello", { headers: {} });
    expect([anonymous.status, anonymous.code]).toEqual([401, "unauthenticated"]);
    expect(anonymous.headers.get("www-authenticate")).toBe('Bearer realm="flectend"');
    expect(anonymous.headers.get("content-type")).toBe("application/problem+json; charset=utf-8");
    expect(anonymous.headers.get("access-control-allow-origin")).toBeNull();

    for (const authorization of ["Bearer wrong", `Basic ${record.token}`, record.token, ""]) {
      expect((await ask(record, "/v1/hello", { headers: { authorization } })).status).toBe(401);
    }
    // A caller without the token cannot tell a route that exists from one that does not.
    expect((await ask(record, "/nowhere", { headers: {} })).status).toBe(401);
    expect((await ask(record, "/v1/workspaces/ws_x/socket", { headers: {} })).status).toBe(401);

    const rebound = await ask(record, "/v1/hello", {
      headers: { ...bearer, host: `attacker.example:${port}` },
    });
    expect([rebound.status, rebound.code]).toEqual([421, "misdirected_request"]);

    const page = await ask(record, "/v1/hello", {
      headers: { ...bearer, origin: `http://127.0.0.1:${port}` },
    });
    expect([page.status, page.code]).toEqual([403, "origin_forbidden"]);

    expect((await ask(record, "/v1/hello", { headers: bearer })).status).toBe(200);
    const named = await ask(record, "/v1/hello", {
      headers: { ...bearer, host: `localhost:${port}` },
    });
    expect(named.status).toBe(200);
  });
});

describe("routes", () => {
  test("answers unknown paths, wrong methods and bad bodies with problem details", async () => {
    const { daemon } = await testDaemon();
    const { record } = daemon;
    const cwd = await tempDirectory("flecten-daemon-routes-");
    const code = async (path: string, init?: Parameters<typeof ask>[2]) => {
      const answer = await ask(record, path, init);
      return [answer.status, answer.code];
    };

    expect(await code("/v1/nothing")).toEqual([404, "not_found"]);
    expect(await code("/v2/hello")).toEqual([404, "not_found"]);
    expect(await code("/v1/workspaces/a/b/c")).toEqual([404, "not_found"]);
    expect(await code("/v1/hello", post(record, "{}"))).toEqual([405, "method_not_allowed"]);
    expect(await code("/v1/shutdown")).toEqual([405, "method_not_allowed"]);
    expect(await code("/v1/workspaces/ws_missing", { method: "DELETE" })).toEqual([
      404,
      "workspace_not_found",
    ]);

    const open = JSON.stringify({ cwd });
    expect(await code("/v1/workspaces", post(record, open, "text/plain"))).toEqual([
      415,
      "unsupported_media_type",
    ]);
    expect(
      await code("/v1/workspaces", post(record, open, "application/x-www-form-urlencoded")),
    ).toEqual([415, "unsupported_media_type"]);
    expect(await code("/v1/workspaces", post(record, "{not json"))).toEqual([400, "invalid_json"]);
    for (const body of [
      { cwd: "relative/path" },
      { cwd: join(cwd, "missing") },
      { cwd, extra: true },
      { projectless: true },
      [],
    ]) {
      expect(await code("/v1/workspaces", post(record, JSON.stringify(body)))).toEqual([
        422,
        "invalid_workspace",
      ]);
    }
    expect(
      await code("/v1/workspaces", post(record, open, "application/json; charset=utf-8")),
    ).toEqual([200, undefined]);
  });

  test("addresses a folder by a stable id and refuses the other project mode", async () => {
    const { client } = await testDaemon();
    const cwd = await tempDirectory("flecten-daemon-id-");
    const first = await client.open(cwd);
    expect(first.id.startsWith("ws_")).toBe(true);
    expect(first.id).toHaveLength(19);
    expect(first.projectless).toBe(false);

    expect((await client.open(join(cwd, "."))).id).toBe(first.id);
    expect((await client.workspaces()).map((workspace) => workspace.id)).toEqual([first.id]);
    expect(await refusal(client.open(cwd, true))).toEqual([409, "workspace_conflict"]);

    const other = await client.open(await tempDirectory("flecten-daemon-id-"));
    expect(other.id).not.toBe(first.id);
    expect(await client.workspaces()).toHaveLength(2);
  });

  test("validates the command envelope and the workspace of a command", async () => {
    const { daemon, client } = await testDaemon();
    const { record } = daemon;
    const { id } = await runningWorkspace(client, await tempDirectory("flecten-daemon-cmd-"));
    const commands = `/v1/workspaces/${id}/commands`;
    const code = async (path: string, init?: Parameters<typeof ask>[2]) => {
      const answer = await ask(record, path, init);
      return [answer.status, answer.code];
    };

    for (const command of [
      { type: "no.such.command" },
      { requestId: "r" },
      { type: "status", requestId: 7 },
      "status",
    ]) {
      expect(await code(commands, post(record, JSON.stringify(command)))).toEqual([
        422,
        "invalid_command",
      ]);
    }
    expect(await code(commands)).toEqual([405, "method_not_allowed"]);
    expect(await code(commands, post(record, "{}", "text/plain"))).toEqual([
      415,
      "unsupported_media_type",
    ]);
    expect(
      await code("/v1/workspaces/ws_missing/commands", post(record, '{"type":"status"}')),
    ).toEqual([404, "workspace_not_found"]);
    expect(await code(`/v1/workspaces/${id}/unknown`)).toEqual([404, "not_found"]);
    expect(await code(`/v1/workspaces/${id}/socket`)).toEqual([426, "upgrade_required"]);
    expect(await code(`/v1/workspaces/${id}/events`, post(record, "{}"))).toEqual([
      405,
      "method_not_allowed",
    ]);
  });
});

describe("commands over HTTP", () => {
  test("returns the response of the runtime and keeps a given request id", async () => {
    const { daemon, client, profile } = await testDaemon();
    const workspace = await runningWorkspace(client, await tempDirectory("flecten-daemon-http-"));

    const generated = await client.send(workspace.id, { type: "sessions.list", text: "привет" });
    expect(generated).toMatchObject({
      type: "response",
      ok: true,
      echo: "sessions.list",
      text: "привет",
    });
    expect(String(generated.requestId).startsWith("http-")).toBe(true);

    const named = await client.send(workspace.id, { type: "status", requestId: "mine" });
    expect(named.requestId).toBe("mine");

    // The runtime is told where it works through its environment, as under the desktop shell.
    const socket = await openSocket(daemon.record, workspace.id);
    socket.send({ type: "hello" });
    const status = await socket.next((frame) => frame.message.type === "status");
    expect(status.message).toMatchObject({ cwd: workspace.cwd, profile, projectless: false });
  });

  test("gives up on a command the runtime never answers", async () => {
    const { client } = await testDaemon({ commandTimeoutMs: 120 });
    const { id } = await runningWorkspace(client, await tempDirectory("flecten-daemon-slow-"));
    expect(await refusal(client.send(id, { type: "status", fake: "silent" }))).toEqual([
      504,
      "command_timeout",
    ]);
    expect(await client.send(id, { type: "status" })).toMatchObject({ ok: true });
  });
});
