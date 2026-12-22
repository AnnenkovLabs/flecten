import { z } from "zod";
import { type LinkFrame, LinkFrameSchema, type ServerComputer } from "../../shared/server";
import { savedProjects } from "../app/project-list";
import { commandIssue, commandTimeout } from "../daemon/command-check";
import type { ObservedWorkspace } from "../daemon/lines";
import { DaemonError } from "../daemon/problem";
import type { Connection, Devices } from "../daemon/remote/devices";
import type { Storage } from "../daemon/remote/storage";
import type { WorkspaceRegistry } from "../daemon/workspaces";
import { canonicalPath } from "../util/canonical-path";
import { redact } from "../util/redact";

/** What the daemon lends the hub: where Lines lives, what happens to what a computer reports. */
export interface HubHooks {
  registry: WorkspaceRegistry;
  home(): string | undefined;
  observe(workspace: ObservedWorkspace, message: Record<string, unknown>): void;
  activity(): void;
  online(computerId: string, online: boolean): void;
  /** `server.*` commands of a forward frame. */
  execute(command: Record<string, unknown>): Promise<unknown>;
  commandTimeoutMs: number;
}

/** A forward frame carries the wire command and, when it is not for the Lines home, its folder. */
export const ForwardSchema = z.object({
  workspace: z.string().optional(),
  command: z.record(z.string(), z.unknown()),
});

export interface LinkData {
  link: { deviceId: string };
  connection?: Connection;
}

const CALL_TIMEOUT_MS = 60_000;
const GOING_AWAY = 1001;
const POLICY = 1008;

interface Link {
  ws: Bun.ServerWebSocket<LinkData>;
  name: string;
  calls: Map<string, { done(frame: Extract<LinkFrame, { type: "result" }>): void }>;
  detach: Map<string, (released: boolean) => void>;
}

/** The server's side of the links: one WebSocket per linked computer, calls out, forwards in. */
export class LinkHub {
  readonly #links = new Map<string, Link>();
  readonly #observed = new Map<string, ObservedWorkspace>();

  constructor(
    private readonly storage: Storage,
    private readonly devices: Devices,
    private readonly hooks: HubHooks,
  ) {}

  computers(): ServerComputer[] {
    return this.storage.devices.flatMap((device) =>
      device.kind === "computer"
        ? [
            {
              id: device.id,
              name: device.label,
              online: this.#links.has(device.id),
              lastSeenAt: device.lastSeenAt,
              projects: device.shared ?? [],
            },
          ]
        : [],
    );
  }

  /** The computer a local project belongs to, by what the computer shared. */
  computerFor(project: string): ServerComputer | undefined {
    return this.computers().find((computer) => computer.projects.some((p) => p.path === project));
  }

  /** Runs one daemon command on the computer; resolves with the runtime's response document. */
  async call(project: string, command: Record<string, unknown>): Promise<unknown> {
    const computer = this.computerFor(project);
    const link = computer && this.#links.get(computer.id);
    if (!computer || !link)
      throw new DaemonError(
        409,
        "command_refused",
        `Waiting for ${computer?.name ?? "the computer"} to come online`,
      );
    // A task of a line is the line's from its first message, as it is for a local project.
    if (command.type === "run" && command.origin === "lines")
      this.hooks.observe(this.#pseudo(computer.id, project), command);
    const id = crypto.randomUUID();
    return new Promise((resolve, reject) => {
      const timer = setTimeout(
        () => {
          link.calls.delete(id);
          reject(new DaemonError(504, "command_timeout", "The computer did not answer in time"));
        },
        commandTimeout(command.type, CALL_TIMEOUT_MS),
      );
      link.calls.set(id, {
        done: (frame) => {
          clearTimeout(timer);
          if (frame.ok) resolve(frame.value);
          else reject(new DaemonError(409, "command_refused", frame.error ?? "Not allowed"));
        },
      });
      link.ws.send(JSON.stringify({ type: "call", id, project, command } satisfies LinkFrame));
    });
  }

  /** Accepts a computer's socket; a second connection of the same computer replaces the first. */
  open(ws: Bun.ServerWebSocket<LinkData>) {
    const { deviceId } = ws.data.link;
    this.#links.get(deviceId)?.ws.close(GOING_AWAY, "replaced");
    const device = this.storage.devices.find((item) => item.id === deviceId);
    this.#links.set(deviceId, {
      ws,
      name: device?.label ?? "Computer",
      calls: new Map(),
      detach: new Map(),
    });
    ws.data.connection = this.devices.connect(deviceId, () => ws.close(POLICY, "revoked"));
  }

  async message(ws: Bun.ServerWebSocket<LinkData>, raw: string | Buffer): Promise<void> {
    const link = this.#links.get(ws.data.link.deviceId);
    if (!link || link.ws !== ws) return;
    let json: unknown;
    try {
      json = JSON.parse(String(raw));
    } catch {
      return void ws.close(POLICY, "invalid frame");
    }
    const parsed = LinkFrameSchema.safeParse(json);
    if (!parsed.success) return void ws.close(POLICY, "invalid frame");
    const frame = parsed.data;
    const id = ws.data.link.deviceId;
    switch (frame.type) {
      case "hello":
        this.hooks.online(id, true);
        return this.#share(id, frame.shared);
      case "shared":
        return this.#share(id, frame.projects);
      case "result":
        return link.calls.get(frame.id)?.done(frame);
      case "event":
        if (this.computerFor(frame.project)?.id === id)
          this.hooks.observe(this.#pseudo(id, frame.project), frame.message);
        return;
      case "activity":
        return this.hooks.activity();
      case "forward":
        return this.#forward(link, id, frame);
      case "ping":
        return void ws.send(JSON.stringify({ type: "pong" } satisfies LinkFrame));
      default:
        return;
    }
  }

  close(ws: Bun.ServerWebSocket<LinkData>) {
    const { deviceId } = ws.data.link;
    const link = this.#links.get(deviceId);
    ws.data.connection?.detach();
    if (!link || link.ws !== ws) return;
    this.#links.delete(deviceId);
    for (const release of link.detach.values()) release(false);
    for (const call of link.calls.values())
      call.done({ type: "result", id: "", ok: false, error: `${link.name} went offline` });
    this.hooks.online(deviceId, false);
  }

  #pseudo(computerId: string, project: string): ObservedWorkspace {
    const key = `${computerId}:${project}`;
    let workspace = this.#observed.get(key);
    if (!workspace) {
      workspace = { id: `link_${key}`, cwd: project, retainTask: () => () => undefined };
      this.#observed.set(key, workspace);
    }
    return workspace;
  }

  async #share(deviceId: string, projects: { path: string; name: string }[]) {
    const device = this.storage.devices.find((item) => item.id === deviceId);
    if (!device) return;
    device.shared = projects;
    await this.storage.saveDevices();
  }

  async #forward(
    link: Link,
    id: string,
    frame: Extract<LinkFrame, { type: "forward" }>,
  ): Promise<void> {
    const answer = (value: Omit<Extract<LinkFrame, { type: "result" }>, "type" | "id">) => {
      link.ws.send(JSON.stringify({ type: "result", id: frame.id, ...value } satisfies LinkFrame));
    };
    try {
      const { workspace, command } = ForwardSchema.parse(frame.command);
      if (typeof command.type === "string" && command.type.startsWith("server."))
        return void answer({ ok: true, value: await this.hooks.execute(command) });
      const issue = commandIssue(command);
      if (issue) throw new Error(issue.message);
      const cwd = canonicalPath(workspace ?? this.hooks.home() ?? "");
      const allowed = cwd === this.hooks.home() || this.#saved(cwd);
      if (!allowed) throw new Error("Not allowed");
      const target = this.hooks.registry.open({ cwd });
      if (!link.detach.has(cwd))
        link.detach.set(
          cwd,
          target.attach({
            clientId: `link-${id}`,
            deliver: (entry) =>
              link.ws.send(
                JSON.stringify({
                  type: "push",
                  workspace: cwd,
                  message: JSON.parse(entry.line),
                } satisfies LinkFrame),
              ),
            close: () => undefined,
          }),
        );
      const line = await target.request(
        command as { type: string; requestId?: string },
        this.hooks.commandTimeoutMs,
      );
      answer({ ok: true, value: JSON.parse(line) });
    } catch (error) {
      answer({ ok: false, error: redact(error instanceof Error ? error.message : String(error)) });
    }
  }

  #saved(cwd: string) {
    return savedProjects(this.storage.profile).remembered.some((project) => project.path === cwd);
  }
}
