import { randomUUID } from "node:crypto";
import { connectWorkspace } from "./daemon-link.mjs";

// The sidecar answers the same read-only idle check used for a service restart.
// A terminal or a review can finish without a chat event. Recheck those too.
const IDLE_RECHECK_MS = 10_000;

/**
 * Keep one client attached while a workspace still has work. When in the background,
 * only invalidate the sidebar: never mix its responses, deltas or errors into another chat.
 */
export function workspaceLease({ cwd, release, changed, ...options }) {
  let background = false;
  let probe = null;
  let timer;
  let changedDuringProbe = false;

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
        if (!background) return;
        if (changedDuringProbe) return check(true);
        if (event.ok && syncSessions) changed();
        if (event.ok && event.restartable === true) release();
        return;
      }
      if (!background) {
        options.onMessage(event);
        return;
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
      else check(true);
    },
    onLost: (reason, replacing) => {
      if (!background) options.onLost(reason, replacing);
      else { release(); changed(); }
    },
  });

  return {
    cwd,
    send: socket.send,
    park() {
      background = true;
      check(true);
    },
    focus() {
      background = false;
      clearTimeout(timer);
    },
    close() {
      clearTimeout(timer);
      socket.close();
    },
  };
}
