import { BOOT_MS, type FromWorker, LIMITS, type StepInput, WATCHDOG_MS } from "./protocol";
import type { Sandbox } from "./sandbox";
import { createValidator, type Update } from "./validate";
import type { View } from "./view";

export const WATCH_MS = 100;
const HEARTBEAT_MS = 250;
/** Update intervals: every frame, 36 Hz, 18 Hz. */
const INTERVALS = [0, 1000 / 36, 1000 / 18];
const BUDGET_MS = 4;
/** A decision needs this many updates, or a second of them when each one is slow. */
const SAMPLES = 30;
/** A sentence stays at least this long, so it can be read when there is no voice. Shorter than speech. */
const readingMs = (text: string) => 500 + 55 * text.length;

export const stageStats = { workerMs: 0, applyMs: 0, prepareMs: 0, rateLevel: 0 };

export interface SessionHooks {
  say(text: string, signal: AbortSignal): Promise<void>;
  /** The first frame is in the view. */
  ready(): void;
  /** Sheets changed or the play ended: compose again, returning where managed objects now are. */
  compose(final: boolean): StepInput["home"];
  /** The first spoken sentence is over. */
  beat(update: Update): void;
  /** The top-level code has finished. */
  done(update: Update): void;
  /** The session is finished; the caller decides what to clear. */
  fail(error: string): void;
  /** A callback threw and was dropped, the rest of the play keeps running. */
  warn(error: string): void;
  changed(): void;
}

export interface Session {
  view: View;
  select(id: number): void;
  frame(now: number): void;
  /** Called every WATCH_MS by a timer, which runs even when nothing is rendered. */
  watch(): void;
  stop(): void;
}

export interface Play {
  code: string;
  pictures: string[];
}

export function startSession(
  sandbox: Sandbox,
  play: Play,
  view: View,
  hooks: SessionHooks,
): Session {
  const validate = createValidator(LIMITS, new Set(play.pictures));
  const abort = new AbortController();
  let state: "booting" | "loading" | "running" | "stopped" = "booting";
  let phase = "";
  let inFlight = false;
  let preparing = false;
  // Counted in timer ticks, so a stalled main thread is not mistaken for a stalled worker.
  let missed = 0;
  let sentAt = 0;
  let appliedAt = 0;
  let animated = false;
  let finished = false;
  let beat: "waiting" | "due" | "over" = "waiting";
  let level = 0;
  let cost = 0;
  let samples = 0;
  let since = 0;
  let input: StepInput = { selects: [], said: [], home: [] };

  const stop = () => {
    state = "stopped";
    abort.abort();
    sandbox.kill();
  };
  const fail = (error: string) => {
    stop();
    hooks.fail(error);
  };

  const step = () => {
    inFlight = true;
    missed = 0;
    sentAt = performance.now();
    sandbox.send({ type: "step", time: sentAt / 1000, input: JSON.stringify(input) });
    input = { selects: [], said: [], home: [] };
  };
  const waiting = () => input.said.length || input.selects.length || input.home.length;

  const speak = (id: number, text: string) => {
    const read = new Promise<void>((resolve) => {
      const timer = setTimeout(resolve, readingMs(text));
      abort.signal.addEventListener("abort", () => clearTimeout(timer), { once: true });
    });
    const heard = hooks
      .say(text, abort.signal)
      .catch((error) => hooks.warn(`say: ${error instanceof Error ? error.message : error}`));
    void Promise.all([read, heard]).then(() => {
      if (state === "stopped") return;
      input.said.push(id);
      if (beat === "waiting") beat = "due";
      if (state === "running" && !inFlight) step();
    });
  };

  const show = async (message: FromWorker & { type: "frame" }) => {
    const began = performance.now();
    const update = validate(message.json, message.buffers);
    preparing = true;
    await view.prepare(update, abort.signal);
    preparing = false;
    if (abort.signal.aborted) return;
    const now = performance.now();
    stageStats.prepareMs = now - began;
    // The first frame appears in place; later ones blend only while the rate is reduced.
    const blendMs = state === "running" && level > 0 ? Math.min(100, now - appliedAt) : 0;
    const recompose = view.apply(update, now, blendMs);
    const ending = message.done && !finished;
    finished ||= message.done;
    if (recompose || ending) input.home.push(...hooks.compose(finished));
    if (update.nodes.length || update.removed.length) hooks.changed();
    appliedAt = now;
    animated = update.animated;
    inFlight = false;
    missed = 0;
    for (const error of update.errors) hooks.warn(error);
    for (const [id, text] of update.says) speak(id, text);
    if (state === "loading") {
      if (update.errors.length) return fail(update.errors.join("; "));
      state = "running";
      hooks.ready();
    }
    if (beat === "due") {
      beat = "over";
      hooks.beat(update);
    }
    if (ending) hooks.done(update);
    const applyMs = performance.now() - now;
    const workerMs = Number(message.ms) || 0;
    stageStats.workerMs = workerMs;
    stageStats.applyMs = applyMs;
    if (!animated) return;
    if (!samples) since = now;
    cost += workerMs + applyMs;
    if (++samples < SAMPLES && (now - since < 1000 || samples < 5)) return;
    // Cost per rendered frame: an update is spread over 1, 2 or 4 frames.
    if (cost / samples / 2 ** level > BUDGET_MS && level < INTERVALS.length - 1) level++;
    stageStats.rateLevel = level;
    cost = samples = 0;
  };

  sandbox.listen((message: FromWorker) => {
    if (state === "stopped") return;
    missed = 0;
    if (message?.type === "booted" && state === "booting") {
      state = "loading";
      sandbox.send({
        type: "run",
        code: play.code,
        pictures: play.pictures,
        time: performance.now() / 1000,
      });
      return;
    }
    if (message?.type === "phase") {
      phase = String(message.phase).slice(0, 40);
      return;
    }
    if (message?.type === "error") return fail(String(message.error).slice(0, 500));
    const expected = state === "loading" || (state === "running" && inFlight);
    if (message?.type !== "frame" || !expected || preparing)
      return fail("the sandbox sent an unexpected message");
    show(message).catch((error) => {
      if (state !== "stopped") fail(error instanceof Error ? error.message : String(error));
    });
  });

  return {
    view,
    select(id) {
      if (input.selects.length < 8) input.selects.push(id);
    },
    frame(now) {
      if (state !== "running" || inFlight) return;
      // 4 ms of slack so that a 72 Hz frame clock does not skip to the next frame.
      if ((animated || waiting()) && now - sentAt >= INTERVALS[level]! - 4) step();
    },
    watch() {
      if (state === "stopped" || preparing) return;
      if (state === "running" && !inFlight) {
        if (performance.now() - sentAt >= HEARTBEAT_MS) step();
        return;
      }
      const limit = state === "booting" ? BOOT_MS : WATCHDOG_MS;
      if (++missed < limit / WATCH_MS) return;
      const where =
        state === "booting"
          ? "while starting the sandbox"
          : `in ${state === "loading" ? phase : "the play"}`;
      fail(`no answer for ${limit} ms ${where}: infinite loop or too much work`);
    },
    stop,
  };
}
