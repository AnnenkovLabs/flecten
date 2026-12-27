import { randomUUID } from "node:crypto";
import { stopChildProcessGracefully } from "./agent-process.mjs";
import { daemonArguments, locateDaemon, observeRestart, openWorkspace, replaceOutdated, restartDaemon, spawnDaemon, waitForRelease } from "./daemon-client.mjs";
import { messageCopy } from "./dialog-copy.mjs";
import { workspaceLease } from "./workspace-lease.mjs";

function workspaceKey({ cwd, location }) {
  return `${location ?? ""}:${cwd}`;
}

/**
 * The shell's side of the core: finds the daemon of the profile or starts one that belongs to
 * this app, attaches to the selected workspace, and passes commands and messages through.
 * It carries no harness logic and no restart policy: a lost core is reported to the window,
 * and the next command connects again.
 */
export function createAgentBridge({
  profile,
  launch,
  env,
  workspace,
  message,
  invalid,
  onDaemon,
  lost,
  log,
  notify,
  locale,
  prepareRestart,
  deps = {},
}) {
  // One id for the life of the app, so a reconnect still receives the replies it waited for.
  const clientId = `app-${randomUUID()}`;
  const queued = [];
  let daemon = null;
  let link = null;
  const background = new Map();
  let generation = 0;
  let connecting = false;
  let ensuring = null;
  let restarting = null;
  let idleRetry = null;

  // A complete snapshot survives renderer reloads and rapid changes of workspace.
  function waiting({ replay = false } = {}) {
    const pending = [...background.values()].flatMap((client) => client.pending());
    if (!replay || pending.length) message({ type: "projects.changed", pending });
  }

  /** One lookup or start at a time, however fast the selected project changes. */
  function ensureDaemon(target) {
    if (daemon?.record) return Promise.resolve(daemon);
    ensuring ??= findOrStartDaemon(target).finally(() => {
      ensuring = null;
    });
    return ensuring;
  }

  async function findOrStartDaemon(target) {
    // A restart can temporarily remove the record of a separately launched host.
    if (restarting) await restarting;
    const found = await locateDaemon(profile, deps).catch((error) => {
      if (error.code !== "host_incompatible") throw error;
      return replaceOutdated(profile, error, { prepare: prepareRestart, copy: messageCopy(locale?.()), deps });
    });
    if (found) {
      // The starter still owns stdin across process generations; only discovery rotates.
      if (daemon?.child) daemon.record = found.record;
      else daemon = { record: found.record, child: null };
      return daemon;
    }
    if (daemon?.child) throw new Error("the service is restarting");
    const spawned = await spawnDaemon({
      profile,
      launch: launch(daemonArguments(profile, target)),
      env: env(),
      log,
      ...deps,
    });
    const own = { record: spawned.record, child: spawned.child };
    spawned.child.once("exit", () => {
      if (daemon === own) daemon = null;
    });
    daemon = own;
    return own;
  }

  function forgetDeadDaemon() {
    const child = daemon?.child;
    if (!child || child.exitCode !== null || child.signalCode !== null) daemon = null;
    else daemon.record = null;
  }

  function trackRestart(operation) {
    restarting = operation.catch(() => "failed").finally(() => { restarting = null; });
    return restarting;
  }

  async function connect(current) {
    const target = workspace();
    const key = workspaceKey(target);
    const parked = background.get(key);
    if (parked) {
      background.delete(key);
      link = parked;
      link.focus();
      if (idleRetry) link.checkIdle();
      for (const command of queued.splice(0)) link.send(command);
      return;
    }
    const { record } = await ensureDaemon(target);
    if (current !== generation) return;
    const { id: workspaceId, from } = await openWorkspace(record, target, deps);
    if (current !== generation) return;
    const client = workspaceLease({
      cwd: target.cwd,
      location: target.location,
      release: () => {
        if (background.get(key) !== client) return;
        background.delete(key);
        if (client.pending().length) waiting();
        client.close();
      },
      changed: () => message({ type: "projects.changed" }),
      waiting,
      notify,
      onIdle: () => {
        const retry = idleRetry;
        idleRetry = null;
        retry?.();
      },
      record,
      workspaceId,
      clientId,
      from,
      onMessage: message,
      onInvalid: invalid,
      onGap: () => lost("the connection to the core was interrupted"),
      onLost: (reason, replacing) => {
        if (link !== client) return;
        if (replacing && !restarting) trackRestart(observeRestart(profile, record, deps));
        link = null;
        forgetDeadDaemon();
        lost(reason, replacing);
      },
      log,
      ...(deps.WebSocketImpl ? { WebSocketImpl: deps.WebSocketImpl } : {}),
    });
    link = client;
    onDaemon?.(record);
    if (idleRetry) link.checkIdle();
    for (const command of queued.splice(0)) link.send(command);
  }

  function start() {
    if (link || connecting) return;
    connecting = true;
    const current = generation;
    connect(current)
      .catch((error) => {
        if (current !== generation) return;
        queued.length = 0;
        forgetDeadDaemon();
        lost(error instanceof Error ? error.message : String(error));
      })
      .finally(() => {
        if (current === generation) connecting = false;
      });
  }

  function detach() {
    generation += 1;
    connecting = false;
    queued.length = 0;
    link?.close();
    link = null;
  }

  return {
    /** Connects to the workspace the shell has selected; safe to call again. */
    start,
    whenIdle(retry) {
      idleRetry = retry;
      link?.checkIdle();
    },
    handoff(enabled) {
      const record = daemon?.record;
      if (!record) return;
      detach();
      for (const client of background.values()) client.close();
      background.clear();
      daemon = null;
      trackRestart(enabled ? observeRestart(profile, record, deps) : waitForRelease(profile, record));
      lost("the service is restarting", true);
    },
    async record() {
      const current = await ensureDaemon(workspace());
      return current.record;
    },
    workspaceId() {
      return link?.workspaceId;
    },
    /** Sends a command, connecting first when there is no core yet. */
    send(command) {
      if (command.type === "hello" && background.size) waiting({ replay: true });
      if (link) {
        link.send(command);
        return;
      }
      queued.push(command);
      start();
    },
    /** One authenticated request for this profile only. Do not delegate service control to a runtime. */
    restart() {
      if (restarting) return restarting;
      if (!daemon?.record) return Promise.resolve("failed");
      return trackRestart(restartDaemon(profile, daemon.record, deps));
    },
    /** Navigation is not Stop. Keep a busy runtime attached until it reports idle. */
    park() {
      if (link) {
        background.set(workspaceKey(link), link);
        link.park();
        link = null;
      }
      detach();
    },
    detach,
    /** Leaves the workspace and stops the daemon when this app started it. */
    async shutdown() {
      detach();
      for (const client of background.values()) client.close();
      background.clear();
      const child = daemon?.child ?? null;
      daemon = null;
      if (child) await stopChildProcessGracefully(child);
    },
    active() {
      return link !== null || connecting || background.size > 0 || Boolean(daemon?.child);
    },
  };
}
