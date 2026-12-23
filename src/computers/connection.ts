import type {
  Computer,
  ComputerActivity,
  ComputerErrorCode,
  ComputerFrame,
  ComputerLoad,
  ComputerProject,
  ComputerStatus,
} from "../../shared/computers";
import { DaemonError } from "../daemon/problem";
import { redact } from "../util/redact";
import { type PeerSocket, rest } from "./heartbeat";
import {
  type Answer,
  betterLink,
  daemonEpoch,
  type Link,
  type LinkEvents,
  openLink,
  peerSocket,
} from "./link";
import { deviceHeaders, PEER_TIMEOUT_MS, peerAddress, revokeDevice, unreachable } from "./pairing";
import { probePeer, reachAny } from "./reach";
import { describeWay, kindOf, toldAddresses, type Way, wayKey, ways } from "./routes";
import type { ComputerStore, SavedComputer } from "./store";
import { MacSchema, type Sender, wakeUp } from "./wake";

const BACKOFF_SECONDS = [1, 2, 4, 8, 15, 30] as const;
const OUTDATED_MS = 5 * 60_000;
/** The first try after a live connection dropped. */
const DROPPED_MS = 200;
const BETTER_MS = 60_000;
const WAKING_MS = 90_000;
const WAKING_STEP_MS = 3_000;

/** How the network looks to the connections; tests replace parts of it. */
export interface Network {
  kind?: typeof kindOf;
  send?: Sender;
  /** How often a better way is looked for. */
  betterMs?: number;
}

export interface ConnectionOptions {
  /** Epoch of this daemon: a peer with the same one is this computer. */
  epoch: string;
  env: Readonly<Record<string, string | undefined>>;
  store: ComputerStore;
  network?: Network | undefined;
  changed(): void;
  log(line: string): void;
}

type Outcome = "online" | "failed" | "refused" | "outdated";

export const offline = () => new DaemonError(409, "command_refused", "The computer is offline.");

/** The one link of this daemon to an added computer: presence, its folders and authenticated calls. */
export class Connection {
  status: ComputerStatus = "connecting";
  error: ComputerErrorCode | null = null;
  latencyMs: number | null = null;
  load: ComputerLoad | null = null;
  /**
   * Grow when the folders, or what runs there, change. They start at the clock, so a restarted
   * daemon never repeats a number a window still holds.
   */
  revision = Date.now();
  activityRevision = Date.now();
  /** Grows when the computer is reached another way, so sockets to it are opened anew at once. */
  generation = 0;
  activity: ComputerActivity[] = [];
  peerEpoch = "";
  saved: SavedComputer;
  projects: ComputerProject[];
  readonly #secret: string;
  readonly #options: ConnectionOptions;
  readonly #stop = new AbortController();
  readonly #waiters = new Set<() => void>();
  readonly #down = new Set<() => void>();
  #link: Link | undefined;
  #wake: AbortController | undefined;
  #wakingUntil = 0;
  #loop: Promise<void> | undefined;

  constructor(
    entry: { saved: SavedComputer; secret: string; projects: ComputerProject[] },
    options: ConnectionOptions,
  ) {
    this.saved = entry.saved;
    this.#secret = entry.secret;
    this.projects = entry.projects;
    this.#options = options;
  }

  start() {
    if (this.#loop || this.#stop.signal.aborted) return;
    this.#loop = this.#run().finally(() => {
      this.#loop = undefined;
    });
  }

  retry() {
    if (this.#loop) this.#wake?.abort();
    else this.start();
  }

  async stop() {
    this.#stop.abort();
    await this.#loop;
  }

  /** Sends the wake packet, then tries to connect every few seconds for a while. */
  async wake() {
    if (this.status === "online" || !this.#wakeable())
      throw new DaemonError(409, "command_refused", "This computer cannot be woken from here.");
    await wakeUp(this.saved.macs ?? [], this.#options.network?.send);
    this.#wakingUntil = performance.now() + WAKING_MS;
    this.retry();
  }

  computer(): Computer {
    const { saved } = this;
    const link = saved.route.kind === "link" ? peerAddress(saved.route.url) : undefined;
    const active = this.#link && wayKey(this.#link.way);
    return {
      id: saved.id,
      name: saved.name,
      route: saved.route.kind,
      address: saved.route.kind === "ssh" ? saved.route.host : (link?.host ?? ""),
      secure: link?.secure ?? true,
      status: this.status,
      error: this.error,
      version: saved.version,
      platform: saved.platform,
      latencyMs: this.latencyMs,
      lastSeenAt: saved.lastSeenAt,
      features: saved.features ?? [],
      routes: this.#ways().map((way) => describeWay(way, active)),
      load: this.load,
      models: saved.models ?? null,
      wakeable: this.status === "offline" && this.#wakeable(),
      revision: this.revision,
      activityRevision: this.activityRevision,
    };
  }

  /** The folders are left out for a caller that already has them as of `known`. */
  listed(known?: number) {
    const { projects, activity, revision, activityRevision } = this;
    return {
      id: this.saved.id,
      revision,
      activityRevision,
      activity,
      ...(known === revision ? {} : { projects }),
    };
  }

  update(patch: Partial<SavedComputer>) {
    this.saved = { ...this.saved, ...patch };
    return this.#options.store
      .save(this.saved)
      .catch((error: unknown) => this.#options.log(`computers: ${redact(String(error))}`));
  }

  whenOnline(signal: AbortSignal): Promise<void> {
    if (this.status === "online") return Promise.resolve();
    return new Promise((resolve, reject) => {
      if (signal.aborted) return reject(signal.reason);
      const done = () => {
        signal.removeEventListener("abort", abort);
        resolve();
      };
      const abort = () => {
        this.#waiters.delete(done);
        reject(signal.reason);
      };
      signal.addEventListener("abort", abort, { once: true });
      this.#waiters.add(done);
    });
  }

  /** Told when the way to the computer is gone, so sockets to it do not wait for a dead network. */
  onDown(listener: () => void) {
    this.#down.add(listener);
    return () => this.#down.delete(listener);
  }

  /** Authenticated request to the computer, refused at once while it is not online. */
  async call(
    method: string,
    path: string,
    init: Omit<RequestInit, "headers"> & { headers?: Record<string, string> } = {},
  ) {
    const origin = this.#link?.origin;
    if (this.status !== "online" || !origin) throw offline();
    const signal = init.signal ?? AbortSignal.timeout(PEER_TIMEOUT_MS);
    return fetch(`${origin}${path}`, {
      ...init,
      method,
      headers: { ...deviceHeaders(origin, this.#secret), ...init.headers },
      redirect: "error",
      signal: AbortSignal.any([this.#stop.signal, signal]),
    }).catch(() => {
      throw offline();
    });
  }

  socket(path: string): PeerSocket {
    if (this.status !== "online" || !this.#link) throw offline();
    return peerSocket(this.#link.origin, path, this.#secret);
  }

  /** Asks the computer to forget this one, while a route to it may still be open. */
  async unpair() {
    const { route, deviceId } = this.saved;
    const origin = this.#link?.origin ?? (route.kind === "link" ? route.url : undefined);
    if (origin) await revokeDevice(origin, deviceId, this.#secret);
  }

  #ways() {
    return ways(this.saved, this.#options.network?.kind ?? kindOf);
  }

  #wakeable() {
    return !!this.saved.macs?.length && this.saved.last?.kind === "lan";
  }

  #set(status: ComputerStatus, error: ComputerErrorCode | null = null) {
    this.status = status;
    this.error = error;
    this.#options.changed();
  }

  async #run() {
    const stop = this.#stop.signal;
    let attempt = 0;
    while (!stop.aborted) {
      this.#set("connecting");
      let outcome: Outcome = "failed";
      let reason: ComputerErrorCode | null = null;
      try {
        outcome = await this.#session(stop);
      } catch (error) {
        reason = error instanceof DaemonError ? (error.reason ?? null) : "unreachable";
      }
      if (stop.aborted || outcome === "refused") return;
      if (outcome !== "outdated") this.#set("offline", reason);
      let delay = (BACKOFF_SECONDS[Math.min(attempt, BACKOFF_SECONDS.length - 1)] ?? 30) * 1000;
      if (outcome === "online") {
        attempt = 0;
        delay = DROPPED_MS;
      } else attempt += 1;
      if (performance.now() < this.#wakingUntil) delay = Math.min(delay, WAKING_STEP_MS);
      if (outcome === "outdated") delay = OUTDATED_MS;
      this.#wake = new AbortController();
      // Jitter keeps many computers from knocking at once.
      await rest(delay * (0.8 + Math.random() * 0.4), AbortSignal.any([stop, this.#wake.signal]));
      this.#wake = undefined;
    }
  }

  async #session(stop: AbortSignal): Promise<Outcome> {
    // The way that worked last goes first.
    const last = this.saved.last?.key;
    const list = this.#ways().sort(
      (a, b) => Number(wayKey(b) === last) - Number(wayKey(a) === last),
    );
    const session = new AbortController();
    const signal = AbortSignal.any([stop, session.signal]);
    try {
      const reached = await this.#reach(list, signal);
      const { probe } = reached;
      if (probe.status === 401) {
        this.#set("refused", "refused");
        return "refused";
      }
      if (!probe.ok) throw unreachable(undefined, `The computer answered ${probe.status}.`);
      const epoch = await daemonEpoch(probe);
      if (!epoch) throw unreachable(undefined, "This is not a Flecten computer.");
      if (epoch === this.#options.epoch) {
        this.#set("refused", "self");
        return "refused";
      }
      let link = this.#open(reached, epoch, signal);
      const better = {
        every: this.#options.network?.betterMs ?? BETTER_MS,
        own: this.#options.epoch,
        ways: () => this.#ways(),
        reach: (ways: Way[], own: AbortSignal) => this.#reach(ways, own),
        open: (answer: Answer, at: string, own: AbortSignal) => this.#open(answer, at, own),
      };
      for (;;) {
        const next = await betterLink(link, signal, better);
        if (!next) break;
        link = next;
      }
      const opened = await link.done;
      if (link.greeted) return "online";
      if (opened || signal.aborted) return "failed";
      // A Flecten too old for this has no such endpoint.
      const { status } = await probePeer(link.origin, this.#secret, signal, "/api/computer");
      if (status !== 404) throw unreachable(undefined, "The computer cannot be reached.");
      this.#set("outdated");
      return "outdated";
    } finally {
      // Ends the sockets and tunnels of every way of this session.
      session.abort();
    }
  }

  #reach(list: Way[], signal: AbortSignal) {
    return reachAny(list, this.#secret, signal, {
      env: this.#options.env,
      moved: (route) => this.update({ route }),
    });
  }

  #open(answer: Answer, epoch: string, signal: AbortSignal) {
    return openLink(answer, epoch, this.#secret, signal, this.#events);
  }

  /** Only the link in use speaks for the computer. */
  readonly #events: LinkEvents = {
    greeted: (link, frame) => this.#greeted(link, frame),
    frame: (link, frame) => {
      if (this.#link === link) this.#told(frame);
    },
    latency: (link, latencyMs) => {
      if (this.#link !== link) return;
      this.latencyMs = latencyMs;
      this.#options.changed();
    },
    ended: (link) => {
      if (this.#link === link) this.#lost();
    },
  };

  #told(frame: ComputerFrame) {
    if (frame.type === "projects") {
      this.projects = frame.projects;
      this.revision += 1;
      this.#options.store.keepProjects(this.saved.id, frame.projects);
    } else if (frame.type === "activity") {
      this.activity = frame.activity;
      this.activityRevision += 1;
    } else if (frame.type === "load") this.load = frame.load;
    else if (frame.type === "addresses")
      void this.update({ addresses: toldAddresses(frame.addresses) });
    else if (frame.type === "models")
      void this.update({ models: frame.models.filter((model) => model.length <= 256) });
    else return;
    this.#options.changed();
  }

  #greeted(link: Link, frame: Extract<ComputerFrame, { type: "hello" }>) {
    const old = this.#link;
    this.#link = link;
    this.peerEpoch = link.epoch;
    void this.update({
      version: frame.version,
      platform: frame.platform,
      features: frame.features.filter((feature) => feature.length <= 32).slice(0, 32),
      addresses: toldAddresses(frame.addresses),
      macs: frame.macs.filter((mac) => MacSchema.safeParse(mac).success),
      last: { kind: link.way.kind, key: wayKey(link.way) },
      ...(this.saved.named ? {} : { name: frame.name.slice(0, 80) || this.saved.name }),
    });
    this.#wakingUntil = 0;
    this.#set("online");
    if (old) {
      // Moved to a better way without going offline: the sockets over the old one start again.
      this.generation += 1;
      for (const listener of this.#down) listener();
      old.stop.abort();
    }
    for (const waiter of this.#waiters) waiter();
    this.#waiters.clear();
  }

  #lost() {
    this.#link = undefined;
    this.status = "offline";
    this.latencyMs = null;
    this.load = null;
    this.activity = [];
    this.activityRevision += 1;
    this.#options.store.flushProjects(this.saved.id);
    void this.update({ lastSeenAt: new Date().toISOString() });
    for (const listener of this.#down) listener();
    this.#options.changed();
  }
}
