import * as THREE from "three";
import type { Frame, Materials, Stage, StageHost } from "../contracts";
import { createGrab } from "./grab";
import { checkLayout } from "./layout-check";
import { createPoster } from "./poster";
import { LIMITS } from "./protocol";
import { createSandbox } from "./sandbox";
import { type Session, stageStats, startSession, WATCH_MS } from "./session";
import { createView, type View } from "./view";

export { stageStats };
export type Result = { ok: true } | { ok: false; error: string };

export interface TableStage extends Stage {
  /** Four PNG data URLs across the last play, from the person's eye. */
  poster(): Promise<string[]>;
}
export interface StageOptions {
  /** Failures after play() has already resolved. */
  onError?(error: string): void;
}

const LEAVE_MS = 350;
/** Where a seated person's eyes are, relative to the anchor, until a frame says otherwise. */
const SEAT = new THREE.Vector3(0, 0.48, 0.76);

export function createStage(host: StageHost, options: StageOptions = {}): TableStage {
  let session: Session | undefined;
  let shown: View | undefined;
  let leaving: { view: View; since: number } | undefined;
  let settle: ((result: Result) => void) | undefined;
  let timer: ReturnType<typeof setInterval> | undefined;
  // One booted sandbox waits in reserve: starting QuickJS and three takes longer than running a play.
  let spare = createSandbox();
  const eye = SEAT.clone();
  const poster = createPoster();
  const grab = createGrab(host.anchor);

  const resolve = (result: Result) => {
    settle?.(result);
    settle = undefined;
    host.lookAt(undefined);
  };

  const animate = (now: number, dt: number) => {
    if (leaving) {
      const t = Math.min(1, (now - leaving.since) / LEAVE_MS);
      leaving.view.root.scale.setScalar(Math.max(0.001, 1 - t * t));
      if (t === 1) {
        leaving.view.dispose();
        leaving = undefined;
      }
      host.shadowDirty();
    }
    if (!shown) return;
    if (shown.advance(now, dt)) host.shadowDirty();
    if (settle && shown === session?.view && !shown.empty) poster.record(shown.root, now);
  };

  /** Stops the running play; its picture stays until the next one is ready. */
  const halt = (reason: string) => {
    resolve({ ok: false, error: reason });
    session?.stop();
    if (session && session.view !== shown) session.view.dispose();
    session = undefined;
  };

  /** What was showing sinks back into the table, then is freed. */
  const retire = () => {
    if (!shown) return;
    leaving?.view.dispose();
    leaving = { view: shown, since: performance.now() };
    shown = undefined;
  };

  const clear = () => {
    halt("cleared");
    retire();
    clearInterval(timer);
    timer = undefined;
    host.shadowDirty();
  };

  const play = (code: string, materials: Materials, signal?: AbortSignal): Promise<Result> => {
    halt("replaced by a newer play");
    if (typeof code !== "string" || code.length > LIMITS.codeChars) {
      return Promise.resolve({
        ok: false,
        error: `code must be a string of at most ${LIMITS.codeChars} characters`,
      });
    }
    if (signal?.aborted) return Promise.resolve({ ok: false, error: "aborted" });
    const sandbox = spare;
    spare = createSandbox();
    return new Promise((done) => {
      const abort = () => halt("aborted");
      signal?.addEventListener("abort", abort, { once: true });
      settle = (result) => {
        signal?.removeEventListener("abort", abort);
        done(result);
      };
      const view = createView(materials.pictures);
      const problems = new Set<string>();
      host.anchor.add(view.root);
      view.root.visible = false;
      const judge = (busy: number[]) =>
        checkLayout(view, eye, busy).forEach((p) => {
          problems.add(p);
        });
      session = startSession(sandbox, { code, pictures: Object.keys(materials.pictures) }, view, {
        say: (text, stop) => host.say(text, stop),
        ready() {
          retire();
          shown = view;
          view.root.visible = true;
          poster.reset(performance.now());
          host.shadowDirty();
        },
        compose(final) {
          const homes = view.sheets.compose(eye, final, performance.now());
          if (!view.empty) host.lookAt(host.anchor.localToWorld(new THREE.Vector3(0, 0.25, 0)));
          return homes;
        },
        beat: (update) => judge(update.busy),
        done(update) {
          problems.clear();
          judge(update.busy);
          for (const line of update.unshown)
            problems.add(
              `what line ${line} made was never shown: pass it to step() or scene.add() it`,
            );
          poster.record(view.root, performance.now(), true);
          resolve(
            problems.size
              ? { ok: false, error: `layout: ${[...problems].slice(0, 5).join("; ")}` }
              : { ok: true },
          );
        },
        fail(error) {
          const running = !settle;
          resolve({ ok: false, error });
          clear();
          if (running) options.onError?.(error);
        },
        warn: (error) => options.onError?.(error),
        changed: () => host.shadowDirty(),
      });
      timer ??= setInterval(() => session?.watch(), WATCH_MS);
    });
  };

  return {
    play,
    clear,
    get showing() {
      return !!shown && !shown.empty;
    },
    touch(raycaster, hand) {
      if (hand && shown) grab.take(hand, raycaster, shown.sheets.all.values());
      if (!shown || shown !== session?.view) return;
      const id = shown.hit(raycaster);
      if (id !== undefined) session.select(id);
    },
    update(frame: Frame) {
      host.anchor.worldToLocal(eye.copy(frame.head.position));
      // A head that is nowhere near a seat (a round, a desktop camera) keeps the layout for the seat.
      if (frame.away > 0.5 || eye.z < 0.25 || eye.length() > 2.5) eye.copy(SEAT);
      const now = performance.now();
      grab.update(frame);
      animate(now, Math.min(0.05, frame.dt));
      session?.frame(now);
    },
    async poster() {
      // Lets the last pop and slide finish before the closing shot.
      await new Promise((done) => setTimeout(done, 900));
      if (shown) poster.record(shown.root, performance.now(), true);
      return poster.render(eye);
    },
  };
}
