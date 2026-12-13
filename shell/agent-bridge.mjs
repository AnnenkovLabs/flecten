import { randomUUID } from "node:crypto";
import { stopChildProcessGracefully } from "./agent-process.mjs";
import { daemonArguments, locateDaemon, observeRestart, openWorkspace, restartDaemon, spawnDaemon } from "./daemon-client.mjs";
import { connectWorkspace } from "./daemon-link.mjs";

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
  lost,
  log,
  deps = {},
}) {
  // One id for the life of the app, so a reconnect still receives the replies it waited for.
  const clientId = `app-${randomUUID()}`;
  const queued = [];
  let daemon = null;
  let link = null;
  let generation = 0;
  let connecting = false;
  let ensuring = null;
  let restarting = null;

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
    const found = await locateDaemon(profile, deps);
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
    const { record } = await ensureDaemon(target);
    if (current !== generation) return;
    const { id: workspaceId, from } = await openWorkspace(record, target, deps);
    if (current !== generation) return;
    link = connectWorkspace({
      record,
      workspaceId,
      clientId,
      from,
      onMessage: message,
      onInvalid: invalid,
      onGap: () => lost("the connection to the core was interrupted"),
      onLost: (reason, replacing) => {
        if (current !== generation) return;
        if (replacing && !restarting) trackRestart(observeRestart(profile, record, deps));
        link = null;
        forgetDeadDaemon();
        lost(reason, replacing);
      },
      log,
      ...(deps.WebSocketImpl ? { WebSocketImpl: deps.WebSocketImpl } : {}),
    });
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
    /** Sends a command, connecting first when there is no core yet. */
    send(command) {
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
    /** Leaves the current workspace, for example before another project opens. */
    detach,
    /** Leaves the workspace and stops the daemon when this app started it. */
    async shutdown() {
      detach();
      const child = daemon?.child ?? null;
      daemon = null;
      if (child) await stopChildProcessGracefully(child);
    },
    active() {
      return link !== null || connecting || Boolean(daemon?.child);
    },
  };
}
