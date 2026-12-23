import { spawn as spawnProcess } from "node:child_process";
import { createRequire } from "node:module";
import { setTimeout as sleep } from "node:timers/promises";
import { watchAgentOutput } from "./agent-output.mjs";

const { DAEMON_PROTOCOL_VERSION, readDaemonRecord, waitForReplacement } = createRequire(import.meta.url)(
  "../shared/daemon-protocol.cjs",
);

const PROBE_TIMEOUT_MS = 1_500;
const OPEN_TIMEOUT_MS = 10_000;
/** A cold start of the compiled core under emulation can take minutes. */
const READY_TIMEOUT_MS = 240_000;

export async function call(record, method, path, body, timeoutMs, fetchImpl) {
  const response = await fetchImpl(`${record.url}${path}`, {
    method,
    headers: {
      authorization: `Bearer ${record.token}`,
      ...(body === undefined ? {} : { "content-type": "application/json" }),
    },
    ...(body === undefined ? {} : { body: JSON.stringify(body) }),
    signal: AbortSignal.timeout(timeoutMs),
  });
  const reply = await response.json().catch(() => null);
  if (!response.ok) {
    const detail = reply && typeof reply.detail === "string" ? reply.detail : `HTTP ${response.status}`;
    throw Object.assign(new Error(`flectend refused the request: ${detail}`), { code: reply?.code });
  }
  return reply;
}

/**
 * The running daemon of the profile, or null when there is none. A daemon that speaks another
 * protocol version is reported, never silently replaced: it may be doing someone's work.
 */
export async function locateDaemon(profile, { fetch: fetchImpl = globalThis.fetch } = {}) {
  const record = readDaemonRecord(profile);
  if (!record) return null;
  let hello;
  try {
    hello = await call(record, "GET", "/v1/hello", undefined, PROBE_TIMEOUT_MS, fetchImpl);
  } catch {
    return null;
  }
  if (!hello || hello.protocolVersion !== DAEMON_PROTOCOL_VERSION) {
    throw new Error(
      `A running Flecten host (version ${hello?.version ?? "unknown"}) is not compatible with this app. Stop it with "flecten host stop" and try again.`,
    );
  }
  return { record };
}

/** Request one restart, never replaying it if the reply or socket was lost. */
export async function restartDaemon(profile, record, deps = {}) {
  try {
    await call(record, "POST", "/v1/restart", {}, 5_000, deps.fetch ?? globalThis.fetch);
  } catch (error) {
    if (error.code === "command_refused") return "busy";
    throw error;
  }
  return observeRestart(profile, record, deps);
}

export async function waitForRelease(profile, record) {
  const signal = AbortSignal.timeout(30_000);
  while (readDaemonRecord(profile)?.epoch === record.epoch) await sleep(100, undefined, { signal });
}

export async function observeRestart(profile, record, deps) {
  await waitForReplacement(record, () => locateDaemon(profile, deps));
  return "restarted";
}

/** A remote workspace is opened through the API once the daemon starts. */
export function daemonArguments(profile, workspace) {
  const args = ["host", "start", "--owned", "--profile", profile];
  if (workspace.location) return args;
  args.push("--open", workspace.cwd);
  if (workspace.projectless) args.push("--projectless");
  return args;
}

/**
 * Starts a daemon that belongs to this app: it stops when the app closes its stdin, so a
 * crash of the app never leaves a core behind. `launch` is the agent launch resolved with
 * `daemonArguments`. Resolves once the daemon listens.
 */
export function spawnDaemon({
  profile,
  launch,
  env,
  log,
  spawn = spawnProcess,
  readyTimeoutMs = READY_TIMEOUT_MS,
}) {
  const child = spawn(launch.command, launch.args, {
    cwd: profile,
    env,
    stdio: ["pipe", "pipe", "pipe"],
    ...launch.options,
  });
  return new Promise((resolve, reject) => {
    let settled = false;
    let lastLine = "";
    const settle = (finish, value) => {
      if (settled) return;
      settled = true;
      clearTimeout(timer);
      finish(value);
    };
    const fail = (error) => {
      if (settled) return;
      try {
        child.kill();
      } catch {}
      settle(reject, error);
    };
    const timer = setTimeout(() => fail(new Error("the core did not start in time")), readyTimeoutMs);
    timer.unref?.();
    watchAgentOutput(child, {
      current: () => true,
      message: (message) => {
        if (message.type !== "daemon.ready") return;
        const record = readDaemonRecord(profile);
        if (record && record.pid === message.pid) settle(resolve, { child, record });
        else fail(new Error("the core started without a discovery record"));
      },
      invalid: () => undefined,
      stderr: (line) => {
        if (line.trim().length > 0) lastLine = line.trim();
        log(line);
      },
      failed: (error) => fail(error),
      exited: (code, signal) =>
        fail(new Error(lastLine || `the core exited before it was ready (${signal ?? `code ${code}`})`)),
    });
  });
}

/**
 * Asks the daemon to serve a folder and returns the workspace id and the cursor to attach
 * from. A runtime that is still starting is read from its first line, as when the shell
 * owned its pipe; a runtime that already works is joined live and asked for its state.
 */
export async function openWorkspace(record, workspace, { fetch: fetchImpl = globalThis.fetch } = {}) {
  const body = { cwd: workspace.cwd, projectless: workspace.projectless, ...(workspace.location ? { location: workspace.location } : {}) };
  const reply = await call(record, "POST", "/v1/workspaces", body, OPEN_TIMEOUT_MS, fetchImpl);
  const info = reply?.workspace;
  const id = info?.id;
  if (typeof id !== "string" || id.length === 0) throw new Error("flectend returned no workspace");
  const from = info.state === "starting" ? info.bootCursor : info.cursor;
  return { id, from: Number.isInteger(from) ? from : null };
}
