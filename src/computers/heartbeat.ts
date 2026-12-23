import { setTimeout as sleep } from "node:timers/promises";
import { type ComputerFrame, ComputerFrameSchema } from "../../shared/computers";
import { PEER_TIMEOUT_MS } from "./pairing";

const PING_MS = 15_000;
const TICK_MS = 5_000;
/** A gap between two ticks this long means the computer slept. */
const SLEPT_MS = 10_000;
const WAKE_MS = 4_000;

export type PeerSocket = WebSocket & { terminate(): void };

/** Waits `ms`; ends early when the signal aborts or the computer was asleep meanwhile. */
export async function rest(ms: number, signal: AbortSignal) {
  const end = performance.now() + ms;
  let last = Date.now();
  while (!signal.aborted && performance.now() < end) {
    const step = Math.max(0, Math.min(TICK_MS, end - performance.now()));
    await sleep(step, undefined, { signal }).catch(() => undefined);
    if (Date.now() - last > SLEPT_MS) return;
    last = Date.now();
  }
}

/**
 * Keeps one `/api/computer` socket alive until it drops, the signal aborts or its tunnel closes.
 * Resolves with whether it ever opened.
 */
export async function holdPresence(
  ws: PeerSocket,
  signal: AbortSignal,
  tunnel: { closed: Promise<void> } | undefined,
  on: { frame(frame: ComputerFrame): void; latency(milliseconds: number): void },
) {
  let opened = false;
  let answered = true;
  let sent = 0;
  let wake: ReturnType<typeof setTimeout> | undefined;
  let pinger: ReturnType<typeof setInterval> | undefined;
  let ticker: ReturnType<typeof setInterval> | undefined;
  const end = () => ws.terminate();
  const ping = () => {
    if (ws.readyState !== WebSocket.OPEN) return;
    answered = false;
    sent = performance.now();
    ws.send(JSON.stringify({ type: "ping" }));
  };
  const opening = setTimeout(end, PEER_TIMEOUT_MS);
  signal.addEventListener("abort", end, { once: true });
  void tunnel?.closed.then(end);
  try {
    await new Promise<void>((done) => {
      ws.addEventListener("close", () => done(), { once: true });
      ws.addEventListener(
        "open",
        () => {
          opened = true;
          clearTimeout(opening);
          pinger = setInterval(() => (answered ? ping() : end()), PING_MS);
          let last = Date.now();
          ticker = setInterval(() => {
            const now = Date.now();
            if (now - last > SLEPT_MS) {
              ping();
              clearTimeout(wake);
              wake = setTimeout(() => {
                if (!answered) end();
              }, WAKE_MS);
            }
            last = now;
          }, TICK_MS);
        },
        { once: true },
      );
      ws.addEventListener("message", (event) => {
        let json: unknown;
        try {
          json = JSON.parse(String(event.data));
        } catch {
          return;
        }
        const parsed = ComputerFrameSchema.safeParse(json);
        if (!parsed.success) return;
        const frame = parsed.data;
        if (frame.type === "pong") {
          answered = true;
          on.latency(Math.round(performance.now() - sent));
          return;
        }
        on.frame(frame);
        // The first round trip is measured at once, not at the first tick.
        if (frame.type === "hello") ping();
      });
    });
  } finally {
    clearTimeout(opening);
    clearTimeout(wake);
    clearInterval(pinger);
    clearInterval(ticker);
    signal.removeEventListener("abort", end);
  }
  return opened;
}
