import { isHuman } from "../../shared/actor";
import type { Event, SessionEvent } from "../core/types";
import { RemoteJobSchema } from "../tools/jobs/remote-schema";
import { isObject } from "../util/json";

// Unknown turn outcomes are not evidence that another request was intended.
const CONTINUING_TURNS = new Set([
  "tool_use",
  "steer",
  "continue_goal",
  "continue_length",
  "continue_empty",
  "continue_protocol",
  "completion_deferred",
  "critic_repair",
  "page_incomplete",
]);

/** The Worker can outlive the Talker, but never the parent's stop or budget. */
export function parentAllowsWorker(events: readonly SessionEvent[]): boolean {
  const assignment = events.findLast((event) => event.type === "worker.acceptance");
  const budget = events.findLast((event) => event.type === "task.budget");
  const state = events.findLast((event) => event.type === "session.state");
  return (
    assignment?.acceptance.phase !== "stopped" &&
    assignment?.acceptance.phase !== "accepted" &&
    !budget?.budget.exceeded &&
    !state?.state.stopRequested &&
    !state?.state.approvals.length &&
    !state?.state.questions?.length
  );
}

/**
 * A crash is not permission to replay a call. Check the current run of each role separately:
 * ids and boundaries in the Worker journal are independent from those in the Talker journal.
 */
export function safeToResume(events: readonly SessionEvent[]): boolean {
  const start = events.findLastIndex((event) => event.type === "session.started");
  const run = events[start];
  if (run?.type !== "session.started" || run.resumed || run.internal || !isHuman(run.actor))
    return false;
  const calls = new Set<string>();
  const approvals = new Set<string>();
  const questions = new Set<string>();
  const jobs = new Set<string>();
  const remote = new Set<string>();
  const turn = events
    .slice(start + 1)
    .findLast((event) => event.type === "turn.started" || event.type === "turn.finished");
  if (turn?.type === "turn.finished" && !CONTINUING_TURNS.has(turn.reason)) return false;
  // A finished claim that was sent back for more work is followed by a new turn.
  let completed = false;
  let lastState: Extract<Event, { type: "session.state" }>["state"] | undefined;
  for (const event of events.slice(start + 1)) {
    switch (event.type) {
      case "session.finished":
      case "run.interrupted":
      case "error":
        return false;
      case "session.state":
        lastState = event.state;
        if (
          lastState.stopRequested ||
          lastState.phase === "stopped" ||
          lastState.phase === "failed"
        )
          return false;
        break;
      case "worker.acceptance":
        if (event.acceptance.phase === "stopped") return false;
        break;
      case "budget":
      case "task.budget":
        if (event.budget.exceeded) return false;
        break;
      case "turn.started":
        completed = false;
        break;
      case "message.finished":
        completed = event.complete === true;
        for (const call of event.toolCalls) calls.add(call.id);
        break;
      case "tool.started":
        calls.add(event.call.id);
        break;
      case "tool.finished":
        if (isObject(event.result.data) && event.result.data.kind === "remote_job") {
          const parsed = RemoteJobSchema.safeParse(event.result.data.job);
          if (!parsed.success) return false;
          const { id, state } = parsed.data;
          if (
            !state ||
            state.status === "running" ||
            state.status === "starting" ||
            state.status === "uncertain"
          )
            remote.add(id);
          else remote.delete(id);
        }
        calls.delete(event.call.id);
        break;
      case "approval.requested":
        approvals.add(event.approval.id);
        break;
      case "approval.resolved":
        if (event.choice === "deny" || event.by === "aborted") return false;
        approvals.delete(event.id);
        break;
      case "question.requested":
        questions.add(event.question.id);
        break;
      case "question.resolved":
        if (event.resolution.status !== "answered") return false;
        questions.delete(event.resolution.id);
        break;
      case "job.started":
        jobs.add(event.job.id);
        break;
      case "job.finished":
        jobs.delete(event.job.id);
        break;
    }
  }
  return !(
    completed ||
    calls.size ||
    approvals.size ||
    questions.size ||
    jobs.size ||
    remote.size ||
    lastState?.approvals.length ||
    lastState?.questions?.length ||
    lastState?.jobs.some((job) => job.status === "running")
  );
}
