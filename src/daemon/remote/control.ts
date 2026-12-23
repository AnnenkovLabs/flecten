import { mkdir } from "node:fs/promises";
import { join } from "node:path";
import { z } from "zod";
import {
  type RemoteSettingsPatch,
  RemoteSettingsPatchSchema,
  type RemoteState,
} from "../../../shared/remote";
import type { Computers } from "../../computers/computers";
import type { Presence } from "../../computers/presence";
import { type HubHooks, LinkHub } from "../../server/hub";
import { Mutex } from "../../util/mutex";
import { allow, notFound, type WorkspaceContext } from "../http";
import { DaemonError, json } from "../problem";
import type { SocketData } from "../socket";
import { SSE_HEARTBEAT_MS } from "../sse";
import { keepAwake } from "./awake";
import { background } from "./background";
import { Devices } from "./devices";
import type { GitHubHook } from "./github";
import { listen, parseBody } from "./listener";
import { Notifications } from "./notifications";
import { Routes } from "./routes";
import { Storage } from "./storage";

interface Options extends WorkspaceContext {
  activity(device: "phone" | "browser" | "desktop"): void;
  profile: string;
  presence: Presence;
  /** Absent in server mode; made after this object, hence asked for when needed. */
  computers?(): Computers | undefined;
  uiDir: string | undefined;
  handoff(enabled: boolean): void;
  /** Server mode: the listener is always on, has no tunnels, and accepts computer links. */
  server?: Omit<HubHooks, "registry" | "commandTimeoutMs">;
  /** Server mode: GitHub webhooks. */
  github?: GitHubHook;
}

export class RemoteControl {
  readonly #options: Options;
  readonly #storage: Storage;
  readonly #devices: Devices;
  readonly #routes: Routes;
  readonly #changes = new Mutex();
  readonly #streams = new Set<(text: string) => void>();
  readonly notifications: Notifications;
  readonly hub: LinkHub | undefined;
  #awake = new AbortController();
  #server: Bun.Server<unknown> | undefined;

  constructor(options: Options) {
    this.#options = options;
    this.#storage = new Storage(options.profile);
    this.#devices = new Devices(this.#storage, () => this.#emit());
    this.#routes = new Routes(this.#storage, () => this.#emit());
    this.notifications = new Notifications(this.#storage, this.#devices);
    this.hub = options.server
      ? new LinkHub(this.#storage, this.#devices, {
          ...options.server,
          registry: options.registry,
          commandTimeoutMs: options.commandTimeoutMs,
        })
      : undefined;
  }

  /** The added computers changed: their chats notify the phone from here. */
  computersChanged() {
    const computers = this.#options.computers?.();
    if (computers) this.notifications.computers(computers.connections(), this.#options.registry);
  }

  async start() {
    if (this.#options.server)
      await this.#storage.change({
        enabled: true,
        lan: false,
        keepAwake: false,
        tailscale: false,
        cloudflare: { mode: "off" },
      });
    else if (this.#storage.config.enabled) await this.#storage.change({});
    await this.#startListener();
  }

  async #startListener() {
    const { enabled, keepAwake: awake } = this.#storage.config;
    if (enabled) {
      await mkdir(join(this.#options.profile, "projectless"), { recursive: true });
      try {
        this.#server = listen({
          ...this.#options,
          storage: this.#storage,
          devices: this.#devices,
          link: this.hub,
          notifications: this.notifications,
        });
      } catch (error) {
        if ((error as NodeJS.ErrnoException).code !== "EADDRINUSE") throw error;
      }
      if (awake) keepAwake(this.#options.registry, this.#awake.signal);
    }
    await this.#routes.configure(enabled && !this.#server);
  }

  async #stopListener() {
    this.#awake.abort();
    this.#awake = new AbortController();
    this.notifications.stop();
    this.#devices.close();
    await Promise.all([this.#server?.stop(true), this.#routes.stop()]);
    this.#server = undefined;
  }

  async stop() {
    await this.#changes.run(async () => {
      await this.#stopListener();
      await this.#storage.close();
    });
  }

  async #change(patch: RemoteSettingsPatch, signal: AbortSignal) {
    const { registry, profile } = this.#options;
    // An owned AppImage host can take over after a unit pointing at a vanished mount failed.
    const restore =
      patch.background &&
      process.platform === "linux" &&
      process.env.APPIMAGE &&
      this.#options.hello().owned;
    const handoff =
      patch.background !== undefined &&
      (patch.background !== this.#storage.config.background || restore);
    if (handoff) await registry.prepareRestart();
    try {
      const bootout = handoff
        ? await background(profile, !!patch.background, signal, this.#options.uiDir)
        : undefined;
      await this.#storage.change(patch);
      if (handoff) {
        this.#emit();
        const finish = () => this.#options.handoff(!!patch.background);
        if (bootout) setTimeout(() => void bootout().then(finish, finish), 20);
        else finish();
      } else {
        await this.#stopListener();
        await this.#startListener();
      }
    } catch (error) {
      if (handoff) registry.cancelRestart();
      throw error;
    }
  }

  /** Where the listener answers from outside right now. */
  addresses() {
    return this.#routes
      .list()
      .flatMap((route) => (route.status === "on" && route.url ? [route.url] : []));
  }

  #state(): RemoteState {
    const { enabled, port, lan, keepAwake, background } = this.#storage.config;
    return {
      enabled,
      port,
      lan,
      keepAwake,
      background,
      routes: this.#routes.list(),
      devices: this.#devices.list(),
    };
  }

  #emit() {
    if (!this.#streams.size) return;
    const text = `data: ${JSON.stringify({ type: "remote.state", state: this.#state() })}\n\n`;
    for (const send of this.#streams) send(text);
  }

  #events(signal: AbortSignal) {
    const encoder = new TextEncoder();
    let close = () => {};
    const stream = new ReadableStream<Uint8Array>({
      start: (controller) => {
        const send = (text: string) => controller.enqueue(encoder.encode(text));
        const timer = setInterval(() => send(": ping\n\n"), SSE_HEARTBEAT_MS);
        close = () => {
          clearInterval(timer);
          this.#streams.delete(send);
          signal.removeEventListener("abort", close);
        };
        this.#streams.add(send);
        signal.addEventListener("abort", close, { once: true });
        send(`data: ${JSON.stringify({ type: "remote.state", state: this.#state() })}\n\n`);
      },
      cancel() {
        close();
      },
    });
    return new Response(stream, {
      headers: { "content-type": "text/event-stream", "cache-control": "no-store" },
    });
  }

  async handle(request: Request, server: Bun.Server<SocketData>, parts: string[]) {
    if (this.#options.stopping()) throw new DaemonError(503, "shutting_down", "daemon is stopping");
    const [, , action, id] = parts;
    if (id && action !== "devices") throw notFound();
    switch (action) {
      case undefined:
        allow(request, "GET", "PATCH");
        if (request.method === "PATCH") {
          const patch = await parseBody(request, RemoteSettingsPatchSchema);
          server.timeout(request, 0);
          await this.#changes.run(() => this.#change(patch, request.signal));
        }
        return json(this.#state());
      case "pairings":
        allow(request, "POST");
        return json(this.#devices.pairing(this.#routes.list()));
      case "devices":
        if (!id) throw notFound();
        allow(request, "DELETE");
        await this.#devices.revoke(id);
        return json(this.#state());
      case "presence": {
        allow(request, "POST");
        const { active } = await parseBody(request, z.object({ active: z.boolean() }));
        this.notifications.presence(active);
        if (active) this.#options.activity("desktop");
        return json({ ok: true });
      }
      case "test-push": {
        allow(request, "POST");
        const sent = await this.notifications.send(
          { kind: "done", project: "Flecten", chat: "Flecten", url: "/" },
          true,
        );
        return json({ sent });
      }
      case "events":
        allow(request, "GET");
        server.timeout(request, 0);
        return this.#events(request.signal);
      default:
        throw notFound();
    }
  }
}
