import { basename } from "node:path";
import { z } from "zod";
import { linesSessionId } from "../../../shared/lines";
import type { RemotePushKind, RemotePushPayload } from "../../../shared/remote";
import type { Workspace } from "../workspace";
import type { Devices } from "./devices";
import type { Storage } from "./storage";
import { sendPush } from "./web-push";

const Id = z.object({ id: z.string() });
const Session = z.object({ sessionId: z.string() });
const Requests = [
  Session.extend({ type: z.literal("approval.requested"), approval: Id }),
  Session.extend({ type: z.literal("approval.resolved"), id: z.string() }),
  Session.extend({ type: z.literal("question.requested"), question: Id }),
  Session.extend({ type: z.literal("question.resolved"), resolution: Id }),
] as const;
const Subagent = Session.extend({
  type: z.literal("subagent.event"),
  event: z.discriminatedUnion("type", Requests),
});
const Transition = z.discriminatedUnion("type", [
  Session.extend({
    type: z.literal("session.started"),
    prompt: z.string(),
    internal: z.boolean().optional(),
    role: z.string().optional(),
    actor: z.string().optional(),
    origin: z.unknown().optional(),
    resumed: z.boolean().optional(),
    continuation: z.boolean().optional(),
  }),
  Session.extend({ type: z.literal("session.titled"), title: z.string() }),
  ...Requests,
  Subagent,
  Session.extend({
    type: z.literal("worker.event"),
    event: z.discriminatedUnion("type", [
      ...Requests,
      Subagent,
      Session.extend({ type: z.literal("session.started") }),
      Session.extend({ type: z.literal("session.finished") }),
    ]),
  }),
  Session.extend({
    type: z.literal("session.finished"),
    result: z.object({
      stopReason: z.enum(["done", "end", "error", "budget", "max_turns", "stopped"]),
    }),
  }),
  Session.extend({ type: z.literal("error"), code: z.literal("run_failed") }),
  z.object({ type: z.literal("response"), sessions: z.array(Id.extend({ title: z.string() })) }),
]);

class Turn {
  title = "";
  prompt = "";
  workerRunning = false;
  excluded = false;
  /** A task a line started: the line asks the person itself, and only when the approval is critical. */
  task = false;
  ended = false;
  readonly approvals = new Set<string>();
  readonly questions = new Set<string>();

  update(
    event: Exclude<z.infer<typeof Transition>, { type: "response" }>,
  ): RemotePushKind | undefined {
    switch (event.type) {
      case "worker.event":
        if (event.event.type === "session.started" || event.event.type === "session.finished") {
          this.workerRunning = event.event.type === "session.started";
          return;
        }
        return this.update(event.event);
      case "subagent.event":
        return this.update(event.event);
      case "session.started":
        this.ended = false;
        this.excluded = event.role === "worker" || event.actor === "twin";
        this.task = event.origin === "lines";
        if (!this.excluded && !event.internal && !event.resumed && !event.continuation)
          this.prompt ||= event.prompt.slice(0, 60);
        return;
      case "session.titled":
        this.title = event.title;
        return;
      case "approval.resolved":
        this.approvals.delete(event.id);
        return;
      case "question.resolved":
        this.questions.delete(event.resolution.id);
        return;
      case "approval.requested":
        if (this.excluded || this.task || this.approvals.has(event.approval.id)) return;
        this.approvals.add(event.approval.id);
        return "approval";
      case "question.requested":
        if (this.excluded || this.questions.has(event.question.id)) return;
        this.questions.add(event.question.id);
        return "question";
      case "error":
      case "session.finished":
        if (this.excluded || this.ended) return;
        this.ended = true;
        if (this.workerRunning) return;
        if (event.type === "error") return "failed";
        if (event.result.stopReason === "stopped") return;
        return ["done", "end"].includes(event.result.stopReason) ? "done" : "failed";
    }
  }
}

export class Notifications {
  readonly #turns = new WeakMap<Workspace, Map<string, Turn>>();
  readonly #storage: Storage;
  readonly #devices: Devices;
  #activeUntil = 0;
  #controller = new AbortController();

  constructor(storage: Storage, devices: Devices) {
    this.#storage = storage;
    this.#devices = devices;
  }

  presence(active: boolean) {
    this.#activeUntil = active ? Date.now() + 120000 : 0;
  }

  observe(workspace: Workspace, message: Record<string, unknown>) {
    if (workspace.info().lines) {
      if (
        message.type === "lines.push" &&
        typeof message.text === "string" &&
        typeof message.lineId === "string" &&
        typeof message.name === "string" &&
        this.#storage.config.enabled &&
        this.#activeUntil <= Date.now()
      )
        void this.send({
          kind: "message",
          chat: message.name,
          project: "Lines",
          text: message.text.slice(0, 200),
          url: `/?project=${encodeURIComponent(workspace.cwd)}&session=${encodeURIComponent(linesSessionId(message.lineId))}`,
        });
      return;
    }
    if (!Transition.options.some((schema) => schema.shape.type.value === message.type)) return;
    const parsed = Transition.safeParse(message);
    if (!parsed.success) return;
    const event = parsed.data;
    const turns = this.#turns.get(workspace) ?? new Map<string, Turn>();
    this.#turns.set(workspace, turns);
    const get = (id: string) => {
      const turn = turns.get(id) ?? new Turn();
      turns.set(id, turn);
      return turn;
    };
    if (event.type === "response") {
      for (const session of event.sessions) get(session.id).title = session.title;
      return;
    }
    const turn = get(event.sessionId);
    const kind = turn.update(event);
    if (!kind || !this.#storage.config.enabled || this.#activeUntil > Date.now()) return;
    void this.send({
      kind,
      chat: (turn.title || turn.prompt).slice(0, 120),
      project: workspace.projectless ? "Chat" : basename(workspace.cwd).slice(0, 120),
      url: `/?project=${encodeURIComponent(workspace.cwd)}&session=${encodeURIComponent(event.sessionId)}`,
    });
  }

  async send(payload: RemotePushPayload, test = false) {
    const vapid = this.#storage.secrets.vapid;
    if (!vapid) return 0;
    const results = await Promise.allSettled(
      this.#storage.devices.map(async (device) => {
        const subscription = device.push;
        if (!subscription || (!test && this.#devices.visible(device.id))) return false;
        const status = await sendPush(subscription, payload, vapid, this.#controller.signal);
        if ((status === 404 || status === 410) && device.push === subscription)
          await this.#devices.push(device);
        return status >= 200 && status < 300;
      }),
    );
    return results.filter((result) => result.status === "fulfilled" && result.value).length;
  }

  stop() {
    this.#controller.abort();
    this.#controller = new AbortController();
  }
}
