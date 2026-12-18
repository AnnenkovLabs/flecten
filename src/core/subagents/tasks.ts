import {
  type ChatPost,
  dialogue,
  type SubagentInfo,
  type SubagentUpdate,
  subagentIdentity,
} from "../../../shared/subagents";
import type { SubagentInvocation } from "../../tools/task/run";
import { markdownValue } from "../../util/markdown";
import type { Event } from "../types";
import { emptyUsage } from "../types/message";
import { type ChatRequest, type Contact, chat, Mailbox, parent, postFromUser } from "./chat";
import type { SubagentRunResult } from "./types";

export const MAX_COMPLETED_SUBAGENTS = 32;
const MAX_LIST_SUMMARY_CHARS = 500;
const MAX_LIST_ERROR_CHARS = 300;

export interface Task {
  info: SubagentInfo;
  sessionId: string;
  controller: AbortController;
  promise: Promise<SubagentRunResult>;
  inbox: Mailbox;
  result?: SubagentRunResult;
}

export function taskState(task: Task) {
  if (task.controller.signal.aborted) return "stopped";
  if (task.result) return task.result.ok ? "succeeded" : "failed";
  if (task.inbox.closed) return "finishing";
  return task.inbox.paused ? "paused" : "running";
}

/** Children belong to the chat, independently of any individual parent run. */
export class SubagentTasks {
  readonly #tasks = new Map<string, Task>();
  readonly inbox = new Mailbox();
  #nextIndex = 0;

  constructor(
    private readonly emit: (event: Event) => void,
    private readonly maxCompleted = MAX_COMPLETED_SUBAGENTS,
  ) {}

  static forSession(emit: (event: Event) => void, history?: readonly Event[], sessionId?: string) {
    const tasks = new SubagentTasks(emit);
    if (history && sessionId) tasks.restore(history, sessionId);
    return tasks;
  }

  refreshRoster() {
    for (const task of this.#tasks.values()) {
      if (!task.result) this.#notify(task);
    }
  }

  #notify(task: Task) {
    const { id, name, agent } = task.info;
    this.inbox.updates.set(
      id,
      `- ${markdownValue(name)} (${markdownValue(agent)}, ${markdownValue(id)}): ${taskState(task)}`,
    );
  }

  get running(): number {
    return [...this.#tasks.values()].filter(
      (task) => !task.result && !task.controller.signal.aborted,
    ).length;
  }

  #create(info: SubagentInfo, sessionId: string): Task {
    const task: Task = {
      info,
      sessionId,
      controller: new AbortController(),
      inbox: new Mailbox(info.id),
      promise: Promise.resolve({ ok: false, summary: "", usage: emptyUsage() }),
    };
    this.#tasks.set(info.id, task);
    return task;
  }

  restore(events: readonly Event[], sessionId: string): void {
    const seen = new Set<string>();
    for (const e of events) {
      if (e.type === "subagent.started") {
        this.#nextIndex++;
        this.#create(e.subagent, sessionId);
      } else if (e.type === "subagent.finished") {
        const task = this.#tasks.get(e.id);
        if (!task) continue;
        const { error, data, summary, ok, usage } = e.result;
        const { input, output, cached, cost, reasoning, cacheWrite } = usage;
        task.result = {
          ok,
          summary,
          data,
          ...(error !== undefined ? { error } : {}),
          usage: {
            input,
            output,
            cached,
            ...(cost !== undefined ? { cost } : {}),
            ...(reasoning !== undefined ? { reasoning } : {}),
            ...(cacheWrite !== undefined ? { cacheWrite } : {}),
          },
        };
        task.promise = Promise.resolve(task.result);
        task.inbox.closed = true;
        if (e.cancelled) task.controller.abort();
      } else if (e.type === "subagent.event" && e.event.type === "subagent.update") {
        const task = this.#tasks.get(e.id);
        if (!task) continue;
        const update = e.event.update;
        if (update.kind === "delete") this.#forget(e.id);
        if (update.kind === "peers") task.inbox.peers = update.allowed;
        if (update.kind === "message") {
          const m = update.message;
          task.inbox.record(m);
          const pair = dialogue(m);
          if ((!pair || pair.some((p) => p.id === parent.id)) && !seen.has(m.id)) {
            seen.add(m.id);
            this.inbox.record(m);
          }
        }
      }
    }
    for (const task of this.#tasks.values()) {
      if (task.result) continue;
      task.controller.abort();
      task.inbox.closed = true;
      task.result = {
        ok: false,
        summary: "",
        usage: emptyUsage(),
        error: "Interrupted child session.",
      };
      task.promise = Promise.resolve(task.result);
    }
    this.#pruneCompleted();
  }

  start(
    input: {
      agent: string;
      prompt: string;
      context?: string | undefined;
      allowPeers?: boolean | undefined;
    },
    invocation: SubagentInvocation,
    sessionId: string,
    callId: string,
  ): Task {
    const info: SubagentInfo = {
      id: `sa_${crypto.randomUUID()}`,
      callId,
      ...subagentIdentity(this.#nextIndex++),
      agent: input.agent,
      prompt: input.prompt,
    };
    const task = this.#create(info, sessionId);
    this.emit({ type: "subagent.started", sessionId, subagent: info });
    if (input.allowPeers === false) this.control(task, { kind: "peers", allowed: false });
    task.promise = invocation.runner
      .run(input.agent, input.prompt, {
        runChild: invocation.runChild,
        signal: task.controller.signal,
        chat: {
          self: { id: info.id, name: info.name },
          inbox: task.inbox,
          execute: (args, signal) => this.communicate(args, signal, task),
        },
        ...(input.context === undefined ? {} : { parentContext: input.context }),
        onEvent: (event) => this.emit({ type: "subagent.event", sessionId, id: info.id, event }),
      })
      .catch(
        (error: unknown): SubagentRunResult => ({
          ok: false,
          summary: "",
          usage: emptyUsage(),
          error: String(error),
        }),
      )
      .then((result) => {
        task.result = result;
        task.inbox.closed = true;
        task.inbox.wake();
        this.emit({
          type: "subagent.finished",
          sessionId,
          id: info.id,
          result,
          cancelled: task.controller.signal.aborted,
        });
        this.#notify(task);
        this.inbox.wake();
        this.#pruneCompleted();
        return result;
      });
    return task;
  }

  #publish(task: Task, update: SubagentUpdate) {
    this.emit({
      type: "subagent.event",
      sessionId: task.sessionId,
      id: task.info.id,
      event: { type: "subagent.update", sessionId: task.sessionId, update },
    });
  }

  #contacts() {
    const owner: Contact = {
      ...parent,
      role: "parent",
      state: "running",
      inbox: this.inbox,
      publish: () => {},
    };
    const contact = (t: Task): Contact => ({
      id: t.info.id,
      name: t.info.name,
      role: t.info.agent,
      state: taskState(t),
      inbox: t.inbox,
      publish: (update) => this.#publish(t, update),
    });
    return [owner, ...Array.from(this.#tasks.values(), contact)];
  }

  post(message: ChatPost) {
    return postFromUser(this.#contacts(), message);
  }

  communicate(args: ChatRequest, signal: AbortSignal, sender?: Task): Promise<string> {
    const contacts = this.#contacts();
    const from = contacts.find((c) => c.id === (sender?.info.id ?? parent.id));
    if (!from) return Promise.reject(new Error("Unknown sender."));
    return chat(from, contacts, args, signal);
  }

  control(task: Task, update: Extract<SubagentUpdate, { kind: "pause" | "peers" }>): boolean {
    if (task.inbox.closed || !this.#tasks.has(task.info.id)) return false;
    if (update.kind === "pause") {
      task.inbox.pause(update.paused);
      this.inbox.wake();
    } else {
      task.inbox.peers = update.allowed;
      task.inbox.updates.set("peers", `Peer messaging: ${update.allowed ? "enabled" : "disabled"}`);
      if (!update.allowed) {
        task.inbox.discardPending();
        for (const other of this.#tasks.values()) other.inbox.discardPending(task.info.id);
      }
    }
    this.#publish(task, update);
    return true;
  }

  list() {
    return [...this.#tasks.values()].map((task) => ({
      ...task.info,
      prompt: task.info.prompt.slice(0, MAX_LIST_SUMMARY_CHARS),
      state: taskState(task),
      allowPeers: task.inbox.peers,
      ...(task.result
        ? {
            result: {
              ok: task.result.ok,
              summary: task.result.summary.slice(0, MAX_LIST_SUMMARY_CHARS),
              ...(task.result.error
                ? { error: task.result.error.slice(0, MAX_LIST_ERROR_CHARS) }
                : {}),
            },
          }
        : {}),
    }));
  }

  get(id: string): Task | undefined {
    return this.#tasks.get(id) ?? [...this.#tasks.values()].find((t) => t.info.name === id);
  }

  stop(id: string): boolean {
    const task = this.get(id);
    if (!task || task.result || task.controller.signal.aborted) return false;
    task.inbox.closed = true;
    task.controller.abort("Subagent stopped explicitly");
    task.inbox.wake();
    return true;
  }

  async delete(task: Task): Promise<void> {
    this.stop(task.info.id);
    await task.promise;
    this.#publish(task, { kind: "delete" });
    this.#forget(task.info.id);
  }

  stopAll(): number {
    let stopped = 0;
    for (const id of this.#tasks.keys()) if (this.stop(id)) stopped++;
    return stopped;
  }

  async dispose(): Promise<void> {
    this.stopAll();
    await Promise.allSettled([...this.#tasks.values()].map((task) => task.promise));
    this.#tasks.clear();
  }

  #forget(id: string) {
    this.#tasks.delete(id);
    this.inbox.remove(id);
    this.inbox.updates.delete(id);
  }

  #pruneCompleted(): void {
    const completed = [...this.#tasks.values()].filter((t) => t.result);
    for (const task of completed.slice(0, -Math.max(1, this.maxCompleted)))
      this.#forget(task.info.id);
  }
}
