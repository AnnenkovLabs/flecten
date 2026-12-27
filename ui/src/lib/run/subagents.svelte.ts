import type { AgentMessage, SubagentInfo, SubagentResult } from "../../../../shared/subagents";
import { toolAction } from "../agent";
import { Messenger } from "../messenger.svelte";
import type { AgentEvent, AgentToolCall, RunAction } from "../types";
import { ThreadView } from "./thread.svelte";
import { emptyTokenUsage, tokenUsageEvent } from "./token-usage";

export interface SubagentView extends SubagentInfo {
  chat: AgentMessage[];
  allowPeers: boolean;
  deleted?: boolean;
  status: "paused" | "running" | "succeeded" | "failed" | "stopped" | "interrupted";
  thread: ThreadView;
  usage: ReturnType<typeof emptyTokenUsage>;
  result?: SubagentResult;
  stopping: boolean;
  messages: string[];
}
type ChildEvent = Extract<
  AgentEvent,
  { type: "subagent.started" | "subagent.event" | "subagent.finished" }
>;

/** Each child keeps its own transcript; parent stop events never settle these views. */
export class SubagentsView {
  messenger = $state(new Messenger());
  items = $state<SubagentView[]>([]);
  /** The sessions the children ran in: their checkpoints are steps of this chat. */
  readonly sessions = new Set<string>();
  #byId = new Map<string, SubagentView>();
  reset(): void {
    this.messenger = new Messenger();
    this.items = [];
    this.sessions.clear();
    this.#byId.clear();
  }
  byId(id: string): SubagentView | undefined {
    return this.#byId.get(id);
  }
  idsByCallId(callId: string): string[] {
    const ids: string[] = [];
    for (const item of this.items) {
      if (item.callId === callId) ids.push(item.id);
    }
    return ids;
  }
  interruptRunning(): string[] {
    const interrupted: string[] = [];
    for (const item of this.items) {
      if (item.status === "running" || item.status === "paused") {
        item.status = "interrupted";
        item.stopping = false;
        item.thread.interruptTools();
        interrupted.push(item.id);
      }
    }
    return interrupted;
  }
  disconnected(): void {
    this.interruptRunning();
  }
  apply(
    envelope: ChildEvent,
    timing: Pick<AgentEvent, "timestamp" | "reasoningStartedAt"> = envelope,
  ): void {
    if (envelope.type === "subagent.started") {
      if (this.#byId.has(envelope.subagent.id)) return;
      this.items.push({
        ...envelope.subagent,
        status: "running",
        thread: new ThreadView(),
        usage: emptyTokenUsage(),
        stopping: false,
        messages: [],
        chat: [],
        allowPeers: true,
      });
      const stored = this.items[this.items.length - 1];
      if (stored) this.#byId.set(stored.id, stored);
      return;
    }
    const item = this.#byId.get(envelope.id);
    if (!item) return;
    if (envelope.type === "subagent.finished") {
      item.result = envelope.result;
      item.status = envelope.cancelled ? "stopped" : envelope.result.ok ? "succeeded" : "failed";
      item.stopping = false;
      item.thread.interruptTools();
      return;
    }
    const event = envelope.event;
    if (event.sessionId) this.sessions.add(event.sessionId);
    if (event.type === "subagent.update") {
      const update = event.update;
      switch (update.kind) {
        case "message":
          if (!item.chat.some((m) => m.id === update.message.id)) item.chat.push(update.message);
          break;
        case "peers":
          item.allowPeers = update.allowed;
          break;
        case "pause":
          item.status = update.paused ? "paused" : "running";
          break;
        case "delete":
          item.deleted = true;
          this.items = this.items.filter((entry) => entry.id !== item.id);
          break;
      }
      return;
    }
    item.usage = tokenUsageEvent(item.usage, event);
    const thread = item.thread;
    switch (event.type) {
      case "session.started":
        thread.beginRun(null, undefined, timing.timestamp);
        return;
      case "turn.started":
        thread.turnStarted(event.turn, timing.timestamp);
        return;
      case "message.started":
        thread.appendText("", timing.timestamp);
        return;
      case "message.delta":
        thread.appendText(event.text, timing.timestamp);
        return;
      case "reasoning.delta":
        thread.reasoningDelta(event.text, timing.timestamp);
        return;
      case "message.reset":
        thread.messageReset("main", event.reason);
        return;
      case "message.finished":
        if (event.toolCalls.length > 0 && event.text.trim())
          item.messages.push(event.display?.text ?? event.text);
        thread.finishMessage(
          event.display?.text ?? event.text,
          event.display?.reasoning ?? event.reasoning,
          event.toolCalls,
          event.display?.summary ?? event.summary,
          timing.timestamp,
          timing.reasoningStartedAt,
        );
        return;
      case "tool_call.progress":
        thread.progressToolCall(event.index, event.name, event.delta, timing.timestamp);
        return;
      case "tool.started":
        thread.startTool(event.call, "main", timing.timestamp);
        return;
      case "tool.explained":
        thread.explainTool(event.callId, event.explanation);
        return;
      case "tool.output":
        thread.toolOutput(event.callId, event.text, event.image);
        return;
      case "tool.finished":
        thread.finishTool(event.call, event.result, "main", timing.timestamp);
        return;
      case "session.finished":
        thread.finishRun(event.result, timing.timestamp);
        return;
      case "error":
        thread.note("x", "", "", event.message);
        return;
    }
  }
  syncActions(thread: ThreadView, ids?: Iterable<string>): void {
    const targets: SubagentView[] = [];
    if (ids) {
      for (const id of ids) {
        const found = this.#byId.get(id);
        if (found) targets.push(found);
      }
    } else {
      targets.push(...this.#byId.values());
    }
    for (const item of targets) {
      const action = this.action(item);
      if (item.deleted) this.#byId.delete(item.id);
      if (thread.syncAction(item.callId, action)) continue;
      for (const row of thread.items) {
        const actions =
          row.kind === "run" ? row.summary.list : row.kind === "worker" ? row.actions : [];
        const index = actions.findIndex((entry) => entry.id === item.callId);
        if (index >= 0) actions[index] = action;
        if (row.kind === "run")
          for (const turn of row.summary.turns) {
            const position = turn.actions.findIndex((entry) => entry.id === item.callId);
            if (position >= 0) turn.actions[position] = action;
          }
      }
    }
  }
  action(item: SubagentView): RunAction {
    const call: AgentToolCall = {
      id: item.callId,
      name: "task",
      args: { agent: item.agent, prompt: item.prompt },
    };
    const result = item.result;
    const action = toolAction(
      call,
      result
        ? {
            ok: result.ok,
            output: result.summary,
            ...(result.error ? { error: result.error } : {}),
            data: { kind: "subagent", agent: item.agent, data: result.data, usage: result.usage },
          }
        : undefined,
    );
    return {
      ...action,
      ...(item.deleted ? {} : { subagent: item }),
      running: item.status === "running",
      state:
        item.status === "stopped"
          ? "cancelled"
          : item.status === "interrupted"
            ? "interrupted"
            : item.status === "running" || item.status === "paused"
              ? "queued"
              : item.status,
      failed: item.status === "failed" || item.status === "interrupted",
    };
  }
}
