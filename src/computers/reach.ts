import { setTimeout as sleep } from "node:timers/promises";
import { deviceHeaders, PEER_TIMEOUT_MS, unreachable } from "./pairing";
import { proves } from "./proof";
import type { Way } from "./routes";
import { openTunnel, prepareSsh, type SshTunnel } from "./ssh";
import type { SavedComputer } from "./store";

const PREPARE_MS = 2 * 60_000;
const STAGGER_MS = 300;

export interface ReachOptions {
  env: Readonly<Record<string, string | undefined>>;
  moved(route: SavedComputer["route"]): Promise<void>;
}

export interface Reached {
  origin: string;
  probe: Response;
  tunnel?: SshTunnel;
}

export async function probePeer(
  origin: string,
  secret: string,
  signal: AbortSignal,
  path = "/api/session",
) {
  return fetch(`${origin}${path}`, {
    headers: deviceHeaders(origin, secret),
    redirect: "error",
    signal: AbortSignal.any([signal, AbortSignal.timeout(PEER_TIMEOUT_MS)]),
  }).catch((error: unknown) => {
    throw unreachable(error, "The computer cannot be reached.");
  });
}

/**
 * The address of a computer and its answer to `/api/session`. Over SSH the tunnel lives as long
 * as `signal`, and a daemon that moved or stopped is found again once.
 */
async function reach(
  route: SavedComputer["route"],
  secret: string,
  signal: AbortSignal,
  options: ReachOptions,
): Promise<Reached> {
  if (route.kind === "link")
    return { origin: route.url, probe: await probePeer(route.url, secret, signal) };
  const { env } = options;
  const through = async (port: number) => {
    const tunnel = await openTunnel(route.host, port, { signal, env });
    try {
      const { origin } = new URL(tunnel.url);
      return { origin, probe: await probePeer(origin, secret, signal), tunnel };
    } catch (error) {
      tunnel.close();
      throw error;
    }
  };
  // A tunnel that does not open at all says why, and SSH setup would not say more.
  const first = await openTunnel(route.host, route.port, { signal, env });
  try {
    const { origin } = new URL(first.url);
    return { origin, probe: await probePeer(origin, secret, signal), tunnel: first };
  } catch {
    first.close();
  }
  const ready = await prepareSsh(route.host, {
    install: false,
    pair: false,
    step: () => undefined,
    signal: AbortSignal.any([signal, AbortSignal.timeout(PREPARE_MS)]),
    env,
  });
  if (ready.port !== route.port) await options.moved({ ...route, port: ready.port });
  return through(ready.port);
}

/**
 * Tries the ways in the given order, a short moment apart, and takes the first that answers the
 * authenticated probe; the rest are aborted. When none does, the answer or the error of the
 * person's own route tells why.
 */
export async function reachAny(
  list: readonly Way[],
  secret: string,
  signal: AbortSignal,
  options: ReachOptions,
): Promise<Reached & { way: Way }> {
  const stops = list.map(() => new AbortController());
  let answered: (Reached & { way: Way }) | undefined;
  let failure: unknown;
  const attempts = list.map(async (way, index) => {
    const own = AbortSignal.any([signal, (stops[index] as AbortController).signal]);
    try {
      await sleep(index * STAGGER_MS, undefined, { signal: own });
      const { route } = way;
      if (way.learned && route.kind === "link" && !(await proves(route.url, secret, own)))
        throw unreachable(undefined, "Another computer answers at this address.");
      const reached = { ...(await reach(route, secret, own, options)), way };
      if (reached.probe.ok) return reached;
      if (!way.learned) answered = reached;
      throw unreachable(undefined, `The computer answered ${reached.probe.status}.`);
    } catch (error) {
      if (!way.learned) failure = error;
      throw error;
    }
  });
  try {
    const winner = await Promise.any(attempts);
    for (const [index, attempt] of attempts.entries())
      if (list[index] !== winner.way) {
        stops[index]?.abort();
        void attempt.then(
          (late) => late.tunnel?.close(),
          () => undefined,
        );
      }
    return winner;
  } catch (error) {
    if (answered) return answered;
    throw failure ?? (error as AggregateError).errors[0];
  }
}
