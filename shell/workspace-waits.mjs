// Keep opaque waiter ids inside one lease. No tool targets, question text, queues
// or other session payloads belong to a different workspace's renderer.
const waitEvents = new Set([
  "session.state", "approval.requested", "approval.resolved", "question.requested",
  "question.resolved", "session.finished", "run.interrupted",
]);

function role() {
  return { approvals: new Set(), questions: new Map(), retired: new Set() };
}

function snapshot(current, state) {
  if (!Array.isArray(state?.approvals) || !Array.isArray(state.questions ?? [])) return;
  if (current.retired.has(state.epoch)) return;
  if (state.epoch === current.epoch && state.revision <= current.revision) return;
  if (current.epoch && current.epoch !== state.epoch) current.retired.add(current.epoch);
  current.epoch = state.epoch;
  current.revision = state.revision;
  current.approvals.clear();
  current.questions.clear();
  for (const approval of state.approvals) {
    if (typeof approval?.id === "string") current.approvals.add(approval.id);
  }
  for (const question of state.questions ?? []) {
    if (typeof question?.id === "string") current.questions.set(question.id, question.background === true);
  }
}

function counts({ main, worker }) {
  return {
    approvals: main.approvals.size + worker.approvals.size,
    questions: main.questions.size + worker.questions.size,
  };
}

/** The outer session id owns both roles, even when a Worker has a different id. */
export function workspaceWaits(cwd, location) {
  const sessions = new Map();

  function update(sessionId, name, event) {
    if (typeof sessionId !== "string" || !sessionId || !waitEvents.has(event?.type)) return false;
    const session = sessions.get(sessionId) ?? { main: role(), worker: role() };
    const current = session[name];
    const before = counts(session);
    switch (event.type) {
      case "session.state":
        snapshot(current, event.state);
        break;
      case "approval.requested":
        if (typeof event.approval?.id === "string") current.approvals.add(event.approval.id);
        break;
      case "approval.resolved":
        current.approvals.delete(event.id);
        break;
      case "question.requested":
        if (typeof event.question?.id === "string") {
          current.questions.set(event.question.id, event.question.background === true);
        }
        break;
      case "question.resolved":
        current.questions.delete(event.resolution?.id);
        break;
      case "session.finished":
      case "run.interrupted": {
        current.approvals.clear();
        // A non-blocking ask can outlive a completed run.
        const done = event.result?.stopReason === "done" || event.result?.stopReason === "end";
        for (const [id, background] of current.questions) {
          if (!done || !background) current.questions.delete(id);
        }
        break;
      }
    }
    const after = counts(session);
    // Keep revision cursors after resolution, so older status reads cannot restore a badge.
    if (after.approvals || after.questions || session.main.epoch || session.worker.epoch) {
      sessions.set(sessionId, session);
    } else sessions.delete(sessionId);
    return before.approvals !== after.approvals || before.questions !== after.questions;
  }

  return {
    apply(event) {
      if (event.type === "status" && Array.isArray(event.sessions)) {
        let changed = false;
        const live = new Set();
        for (const entry of event.sessions) {
          if (typeof entry?.sessionId !== "string") continue;
          live.add(entry.sessionId);
          if (entry.state && update(entry.sessionId, "main", { type: "session.state", state: entry.state })) changed = true;
        }
        for (const [id, session] of sessions) {
          if (!live.has(id)) {
            const { approvals, questions } = counts(session);
            if (approvals || questions) changed = true;
            sessions.delete(id);
          }
        }
        return changed;
      }
      const worker = event.type === "worker.event";
      return update(event.sessionId, worker ? "worker" : "main", worker ? event.event : event);
    },
    snapshot() {
      const pending = [];
      for (const [sessionId, session] of sessions) {
        const { approvals, questions } = counts(session);
        if (approvals || questions) {
          pending.push({ cwd, sessionId, approvals, questions, ...(location ? { location } : {}) });
        }
      }
      return pending;
    },
  };
}
