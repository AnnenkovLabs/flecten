import type { ComputerFrame } from "../../shared/computers";
import { RemoteSessionSchema } from "../../shared/remote";
import { holdPresence, type PeerSocket, rest } from "./heartbeat";
import { deviceHeaders } from "./pairing";
import type { Reached } from "./reach";
import { rank, type Way } from "./routes";

/** One presence socket to a computer, over one way. */
export interface Link {
  origin: string;
  way: Way;
  /** Epoch of the daemon that answered. */
  epoch: string;
  stop: AbortController;
  greeted: boolean;
  /** Settles with the hello of the other side, or when the socket ends without one. */
  hello: Promise<void>;
  /** Settles when the socket ends, with whether it ever opened. */
  done: Promise<boolean>;
}

export type Answer = Reached & { way: Way };

export interface LinkEvents {
  greeted(link: Link, frame: Extract<ComputerFrame, { type: "hello" }>): void;
  frame(link: Link, frame: ComputerFrame): void;
  latency(link: Link, milliseconds: number): void;
  ended(link: Link): void;
}

/** Bun lets a client set the cookie and origin of the upgrade request. */
const HeaderSocket = WebSocket as unknown as new (
  url: string,
  options: { headers: Record<string, string> },
) => PeerSocket;

export function peerSocket(origin: string, path: string, secret: string) {
  const url = `${origin.replace("http", "ws")}${path}`;
  return new HeaderSocket(url, { headers: deviceHeaders(origin, secret) });
}

/** The epoch of the daemon that answered the probe, undefined when it did not answer as one. */
export async function daemonEpoch(probe: Response) {
  if (!probe.ok) return;
  const session = RemoteSessionSchema.safeParse(await probe.json().catch(() => undefined));
  return session.data?.daemon.epoch;
}

/** Holds `/api/computer` until it drops. Online starts with the `hello` of the other side. */
export function openLink(
  { origin, tunnel, way }: Answer,
  epoch: string,
  secret: string,
  signal: AbortSignal,
  on: LinkEvents,
): Link {
  const stop = new AbortController();
  let greet = () => {};
  const hello = new Promise<void>((done) => {
    greet = done;
  });
  const link: Link = {
    origin,
    way,
    epoch,
    stop,
    greeted: false,
    hello,
    done: Promise.resolve(false),
  };
  const own = AbortSignal.any([signal, stop.signal]);
  if (own.aborted) {
    greet();
    return link;
  }
  link.done = holdPresence(peerSocket(origin, "/api/computer", secret), own, tunnel, {
    latency: (milliseconds) => on.latency(link, milliseconds),
    frame: (frame) => {
      if (frame.type === "hello") {
        link.greeted = true;
        on.greeted(link, frame);
        greet();
      } else on.frame(link, frame);
    },
  }).finally(() => {
    greet();
    stop.abort();
    tunnel?.close();
    on.ended(link);
  });
  return link;
}

/**
 * Waits while the link lives, looking for a better way meanwhile. Resolves with the link of one
 * that took over, or with nothing once this one ended.
 */
export async function betterLink(
  link: Link,
  signal: AbortSignal,
  options: {
    every: number;
    /** Epoch of this daemon, so a way that leads back here is not taken. */
    own: string;
    ways(): Way[];
    reach(list: Way[], signal: AbortSignal): Promise<Answer>;
    open(answer: Answer, epoch: string, signal: AbortSignal): Link;
  },
): Promise<Link | undefined> {
  const alive = AbortSignal.any([signal, link.stop.signal]);
  while (!alive.aborted) {
    // Ends early after a sleep, which is when a better way is likely to have appeared.
    await rest(options.every, alive);
    if (alive.aborted) return;
    const list = options.ways().filter((way) => rank(way.kind) < rank(link.way.kind));
    if (!list.length) continue;
    const attempt = new AbortController();
    const own = AbortSignal.any([signal, attempt.signal]);
    try {
      const answer = await options.reach(list, own);
      const epoch = await daemonEpoch(answer.probe);
      if (epoch && epoch !== options.own) {
        const next = options.open(answer, epoch, own);
        await next.hello;
        if (next.greeted) return next;
      }
    } catch {
      // The better way does not answer yet; the one in use stays.
    }
    attempt.abort();
  }
  return;
}
