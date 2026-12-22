import { randomUUID } from "node:crypto";
import { connectWorkspace } from "./daemon-link.mjs";
import { workspaceWaits } from "./workspace-waits.mjs";

// The sidecar answers the same read-only idle check used for a service restart.
// A terminal or a review can finish without a chat event. Recheck those too.
const IDLE_RECHECK_MS = 10_000;

/**
 * Keep one client attached while a workspace still has work. When in the background,
 * only update the sidebar: never mix its responses, deltas or errors into another chat.
 */
export function workspaceLease({ cwd, release, changed, waiting, ...options }) {
  const waits = workspaceWaits(cwd);
  let background = false;
  let probe = null;
  let timer;
  let changedDuringProbe = false;
  let checkingIdle = false;

  function check(syncSessions = false) {
    clearTimeout(timer);
    changedDuringProbe = false;
    probe = { type: "status", forRestart: true, syncSessions, requestId: `idle-${randomUUID()}` };
    socket.send(probe);
    // A timeout is not proof of idleness. A lost socket has its own close path.
    timer = setTimeout(() => check(probe?.syncSessions || changedDuringProbe), IDLE_RECHECK_MS);
    timer.unref?.();
  }

  const socket = connectWorkspace({
    ...options,
    onMessage(event) {
      if (event.type === "response" && probe && event.requestId === probe.requestId) {
        const { syncSessions } = probe;
        probe = null;
        if (!background) {
          if (checkingIdle && event.ok && event.restartable === true) {
            checkingIdle = false;
            clearTimeout(timer);
            options.onIdle();
          }
          return;
        }
        if (changedDuringProbe) return check(true);
        if (event.ok && syncSessions) changed();
        if (event.ok && event.restartable === true) release();
        return;
      }
      const updated = waits.apply(event);
      if (!background) {
        options.onMessage(event);
        if (checkingIdle && !probe && (event.type === "status" || event.type === "session.finished")) check();
        return;
      }
      if (updated) {
        // An idle response captured before this new request must not release its lease.
        if (probe) changedDuringProbe = true;
        waiting();
      }
      if (event.type === "agent.exit") {
        release();
        changed();
        return;
      }
      if (event.type === "session.started" || event.type === "session.finished" || event.type === "session.titled") {
        if (probe) changedDuringProbe = true;
        else check(true);
      }
    },
    onInvalid: () => { if (!background) options.onInvalid(); },
    onGap: () => {
      if (!background) options.onGap();
      else {
        // Recover missed waiter changes as well as the on-disk session index.
        socket.send({ type: "hello" });
        check(true);
      }
    },
    onLost: (reason, replacing) => {
      clearTimeout(timer);
      if (!background) options.onLost(reason, replacing);
      else { release(); changed(); }
    },
  });

  return {
    cwd,
    pending: waits.snapshot,
    send: socket.send,
    checkIdle() {
      checkingIdle = true;
      clearTimeout(timer);
      timer = setTimeout(() => check(), IDLE_RECHECK_MS);
      timer.unref?.();
    },
    park() {
      checkingIdle = false;
      background = true;
      if (waits.snapshot().length) waiting();
      check(true);
    },
    focus() {
      background = false;
      if (waits.snapshot().length) waiting();
      clearTimeout(timer);
    },
    close() {
      clearTimeout(timer);
      socket.close();
    },
  };
}
