import { basename } from "node:path";
import { z } from "zod";
import { AgentUiEventSchema } from "../../../shared/agent-ui";
import { linesSessionId } from "../../../shared/lines";
import type { RemotePushKind, RemotePushPayload } from "../../../shared/remote";
import type { Workspace } from "../workspace";
import type { WorkspaceRegistry } from "../workspaces";
import { Approvals } from "./approvals";
import { AwayChats, type Watched } from "./away";
import type { Devices } from "./devices";
import type { Storage } from "./storage";
import { sendPush } from "./web-push";

const Id = z.object({ id: z.string() });
const Approval = Id.extend({
  humanOnly: z.boolean().optional(),
  risks: z.array(z.unknown()).optional(),
});
const Session = z.object({ sessionId: z.string() });
const Requests = [
  Session.extend({ type: z.literal("approval.requested"), approval: Approval }),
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
  /** Another agent wrote the run: it reports to that chat, and only approvals are the user's. */
  delegated = false;
  /** A task a line started: the line asks the person itself, and only when the approval is critical. */
  task = false;
  ended = false;
  /** The approval that the last `approval` notice is about. */
  asked: z.infer<typeof Approval> | undefined;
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
        this.delegated = event.actor === "agent";
        this.task = event.origin === "lines";
        if (
          !this.excluded &&
          !this.delegated &&
          !event.internal &&
          !event.resumed &&
          !event.continuation
        )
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
        this.asked = event.approval;
        return "approval";
      case "question.requested":
        if (this.excluded || this.delegated || this.questions.has(event.question.id)) return;
        this.questions.add(event.question.id);
        return "question";
      case "error":
      case "session.finished":
        if (this.excluded || this.delegated || this.ended) return;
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
  readonly approvals = new Approvals();
  readonly #away = new AwayChats(this.approvals, (payload) => this.#deliver(payload));

  constructor(storage: Storage, devices: Devices) {
    this.#storage = storage;
    this.#devices = devices;
  }

  /** Something changed on the added computers; chats there are only known from their activity. */
  computers(connections: Iterable<Watched>, registry: WorkspaceRegistry) {
    this.#away.check(connections, registry);
  }

  presence(active: boolean) {
    this.#activeUntil = active ? Date.now() + 120000 : 0;
  }

  observe(workspace: Workspace, message: Record<string, unknown>) {
    if (message.type === "agent.ui") {
      this.#notify(workspace, message);
      return;
    }
    if (workspace.info().lines) {
      if (
        message.type === "lines.push" &&
        typeof message.text === "string" &&
        typeof message.lineId === "string" &&
        typeof message.name === "string"
      )
        this.#deliver({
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
    if (kind) this.#push(kind, workspace, event.sessionId, turn);
  }

  /** `notify_user` reaches paired phones as well as the desktop window. */
  #notify(workspace: Workspace, message: Record<string, unknown>) {
    const parsed = AgentUiEventSchema.safeParse(message);
    if (!parsed.success || parsed.data.action.kind !== "notify") return;
    const { sessionId, action } = parsed.data;
    const turn = this.#turns.get(workspace)?.get(sessionId);
    this.#push("notify", workspace, sessionId, turn, action.message);
  }

  /** Nothing goes out while remote control is off or the person sits at the desktop. */
  #deliver(payload: RemotePushPayload) {
    if (this.#storage.config.enabled && this.#activeUntil <= Date.now()) void this.send(payload);
  }

  #push(kind: RemotePushKind, workspace: Workspace, sessionId: string, turn?: Turn, text?: string) {
    const { cwd, projectless } = workspace;
    const approval =
      kind === "approval" && turn?.asked
        ? this.approvals.offer(turn.asked, { cwd, projectless, sessionId })
        : undefined;
    this.#deliver({
      kind,
      ...(approval ? { approval } : {}),
      chat: (turn?.title || turn?.prompt || "Flecten").slice(0, 120),
      project: workspace.projectless ? "Chat" : basename(workspace.cwd).slice(0, 120),
      ...(text === undefined ? {} : { text: text.slice(0, 200) }),
      url: `/?project=${encodeURIComponent(workspace.cwd)}&session=${encodeURIComponent(sessionId)}`,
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
