import { hostname } from "node:os";
import { z } from "zod";
import {
  COMPUTER_FEATURES,
  type ComputerActivity,
  type ComputerFrame,
  ComputerFrameSchema,
  type ComputerProject,
} from "../../shared/computers";
import { workspaceWaits } from "../../shell/workspace-waits.mjs";
import type { Connection } from "../daemon/remote/devices";
import type { Workspace } from "../daemon/workspace";
import type { WorkspaceRegistry } from "../daemon/workspaces";
import { watchLoad } from "./load";
import { hardwareAddresses } from "./wake";

export interface ComputerSocketData {
  computer: { deviceId: string };
  connection?: Connection;
}

type Socket = Bun.ServerWebSocket<ComputerSocketData>;
interface Options {
  registry: WorkspaceRegistry;
  projects(): Promise<ComputerProject[]>;
  hello(): { version: string; epoch: string };
  /** Where the listener answers right now. */
  addresses(): string[];
  /** Connected models of the profile, undefined while they cannot be told. */
  models(): Promise<string[] | undefined>;
}

const indexEvents = new Set(["session.started", "session.finished", "session.titled"]);
const activityEvents = new Set([
  "status",
  "agent.exit",
  "session.started",
  "session.finished",
  "error",
  "session.state",
  "approval.requested",
  "approval.resolved",
  "question.requested",
  "question.resolved",
  "run.interrupted",
  "worker.event",
]);
const Activity = z.array(z.object({ sessionId: z.string(), running: z.boolean() }));

export class Presence {
  readonly #sockets = new Map<Socket, { projects?: string; activity?: string }>();
  readonly #workspaces = new Map<
    Workspace,
    { running: Set<string>; waits: ReturnType<typeof workspaceWaits> }
  >();
  #activityTimer: ReturnType<typeof setTimeout> | undefined;
  #projectTimer: ReturnType<typeof setTimeout> | undefined;
  #building = false;
  #rebuild = false;
  #unwatch: (() => void) | undefined;
  /** The last frame of each kind that was told, so a computer connecting later gets it too. */
  #load: ComputerFrame | undefined;
  #models = "";
  #addresses = "";

  constructor(private readonly options: Options) {}

  open(ws: Socket) {
    this.#sockets.set(ws, {});
    ws.send(
      JSON.stringify({
        type: "hello",
        name: hostname().slice(0, 80) || "Computer",
        platform: process.platform,
        features: COMPUTER_FEATURES,
        addresses: this.options.addresses().slice(0, 16),
        macs: hardwareAddresses(),
        ...this.options.hello(),
      }),
    );
    if (!this.#unwatch) this.#watch();
    else if (this.#load) ws.send(JSON.stringify(this.#load));
    if (this.#models) ws.send(this.#models);
    void this.#tellModels();
    if (!this.#building) {
      clearTimeout(this.#projectTimer);
      this.#projectTimer = undefined;
      void this.#projects();
    }
  }

  message(ws: Socket, raw: string | Buffer) {
    if (typeof raw !== "string") return;
    try {
      const frame = ComputerFrameSchema.safeParse(JSON.parse(raw));
      if (frame.success && frame.data.type === "ping") ws.send(JSON.stringify({ type: "pong" }));
    } catch {
      // A malformed frame does not change presence.
    }
  }

  close(ws: Socket) {
    this.#sockets.delete(ws);
    if (!this.#sockets.size) this.#rest();
  }

  /** Agents at work on this computer. */
  running() {
    let count = 0;
    for (const { running } of this.#workspaces.values()) count += running.size;
    return count;
  }

  observe(workspace: Workspace, message: Record<string, unknown>) {
    const { type, sessionId } = message;
    if (typeof type !== "string") return;
    if (indexEvents.has(type)) this.refresh();
    if (!activityEvents.has(type)) return;
    if (type === "agent.exit") {
      if (!this.#workspaces.delete(workspace)) return;
    } else {
      const state = this.#workspaces.get(workspace) ?? {
        waits: workspaceWaits(workspace.cwd),
        running: new Set<string>(),
      };
      const before = state.running.size;
      const waitsChanged = state.waits.apply(message);
      if (type === "status") {
        const sessions = Activity.safeParse(message.sessions);
        if (sessions.success)
          state.running = new Set(
            sessions.data.filter((entry) => entry.running).map((entry) => entry.sessionId),
          );
      } else if (typeof sessionId === "string") {
        if (type === "session.started") state.running.add(sessionId);
        else if (type === "session.finished" || (type === "error" && message.code === "run_failed"))
          state.running.delete(sessionId);
      }
      this.#workspaces.set(workspace, state);
      if (!waitsChanged && before === state.running.size && type !== "status") return;
    }
    if (this.#sockets.size && !this.#activityTimer)
      this.#activityTimer = setTimeout(() => {
        this.#activityTimer = undefined;
        this.#activity();
      }, 100);
  }

  refresh() {
    if (!this.#sockets.size) return;
    clearTimeout(this.#projectTimer);
    this.#projectTimer = setTimeout(() => {
      this.#projectTimer = undefined;
      if (this.#building) this.#rebuild = true;
      else void this.#projects();
    }, 500);
  }

  stop() {
    clearTimeout(this.#projectTimer);
    clearTimeout(this.#activityTimer);
    this.#rest();
    for (const ws of this.#sockets.keys()) ws.close(1001, "daemon stopping");
    this.#sockets.clear();
    this.#workspaces.clear();
  }

  /** Reads load, addresses and models while some computer is connected. */
  #watch() {
    this.#addresses = JSON.stringify(this.options.addresses().slice(0, 16));
    this.#unwatch = watchLoad(
      () => this.running(),
      (load) => {
        this.#load = { type: "load", load };
        this.#broadcast(JSON.stringify(this.#load));
      },
      () => {
        const addresses = this.options.addresses().slice(0, 16);
        if (JSON.stringify(addresses) !== this.#addresses) {
          this.#addresses = JSON.stringify(addresses);
          this.#broadcast(JSON.stringify({ type: "addresses", addresses }));
        }
        void this.#tellModels();
      },
    );
  }

  #rest() {
    this.#unwatch?.();
    this.#unwatch = undefined;
    this.#load = undefined;
    this.#models = "";
  }

  async #tellModels() {
    const models = await this.options.models();
    if (!models || !this.#sockets.size) return;
    const frame = JSON.stringify({ type: "models", models });
    if (frame === this.#models) return;
    this.#models = frame;
    this.#broadcast(frame);
  }

  #broadcast(frame: string) {
    for (const ws of this.#sockets.keys()) ws.send(frame);
  }

  async #projects() {
    if (!this.#sockets.size) return;
    this.#building = true;
    try {
      const projects = await this.options.projects();
      const frame = JSON.stringify({ type: "projects", projects });
      for (const [ws, state] of this.#sockets) {
        if (frame === state.projects) continue;
        state.projects = frame;
        ws.send(frame);
      }
      this.#activity();
    } catch {
      // Retry on the next index change. Existing sockets retain their previous list.
    } finally {
      this.#building = false;
      if (this.#rebuild) {
        this.#rebuild = false;
        if (!this.#projectTimer) void this.#projects();
      }
    }
  }

  #activity() {
    const activity: ComputerActivity[] = [];
    for (const [workspace, { running, waits }] of this.#workspaces) {
      const pending = new Map(waits.snapshot().map((entry) => [entry.sessionId, entry]));
      for (const sessionId of new Set([...running, ...pending.keys()])) {
        const entry = pending.get(sessionId);
        activity.push({
          cwd: workspace.cwd,
          sessionId,
          running: running.has(sessionId),
          approvals: entry?.approvals ?? 0,
          questions: entry?.questions ?? 0,
        });
      }
    }
    const frame = JSON.stringify({ type: "activity", activity });
    for (const [ws, state] of this.#sockets) {
      if (state.projects === undefined || frame === state.activity) continue;
      state.activity = frame;
      ws.send(frame);
    }
  }
}
