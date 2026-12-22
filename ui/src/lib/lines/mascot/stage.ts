import { prefersReducedMotion } from "../../motion";
import { characters, type MascotShape } from "./characters";
import { gazeAt } from "./gaze";
import { copyFrame, createMascotRenderer, type MascotRenderer } from "./gl";
import {
  isBrisk,
  isContinuous,
  type MascotActivity,
  nextWake,
  type Pose,
  type PoseInput,
  poseKeys,
  REST,
  stepPose,
  targetPose,
} from "./pose";
import { layoutFor, viewFor } from "./view";

export interface MascotOptions {
  shape: MascotShape;
  /** Per mascot, so none blinks in unison. */
  seed: number;
  activity: MascotActivity;
  paused: boolean;
  size: number;
}

interface Mascot {
  canvas: HTMLCanvasElement;
  context: CanvasRenderingContext2D;
  options: MascotOptions;
  onFail: () => void;
  pose: Pose;
  velocity: Pose;
  visible: boolean;
  dirty: boolean;
  lastStep: number;
  /** Nothing moves before this time, in seconds. */
  asleepUntil: number;
  look: { x: number; y: number } | null;
  hop: { at: number; dir: number } | null;
}

const mascots = new Set<Mascot>();
const seconds = (): number => performance.now() / 1000;
let renderer: MascotRenderer | null = null;
let broken = false;
let frame = 0;
let timer = 0;
let pointer: { x: number; y: number } | null = null;
let listening = false;

/** One shared WebGL canvas serves every mascot; if it cannot exist or is lost, each falls back to its still image. */
function shared(): MascotRenderer | null {
  if (broken) return null;
  if (!renderer) {
    try {
      renderer = createMascotRenderer(() => failAll());
    } catch {
      broken = true;
    }
  }
  return renderer;
}
function failAll(): void {
  broken = true;
  renderer?.dispose();
  renderer = null;
  for (const mascot of mascots) mascot.onFail();
  mascots.clear();
}

const inputOf = (m: Mascot, time: number): PoseInput => ({
  activity: m.options.activity,
  paused: m.options.paused,
  seed: m.options.seed,
  time,
  lively: layoutFor(m.options.size).lively,
  still: prefersReducedMotion(),
  look: m.look,
  hop: m.hop,
});

function draw(m: Mascot): void {
  const gl = shared();
  const context = m.context;
  if (!gl) {
    m.onFail();
    return;
  }
  const { view, backing } = viewFor(m.options.size, Math.min(window.devicePixelRatio || 1, 2));
  if (m.canvas.width !== backing) {
    m.canvas.width = backing;
    m.canvas.height = backing;
  }
  gl.render(characters[m.options.shape], m.pose, view);
  copyFrame(gl, context, view.px);
}

function changing(a: Pose, b: Pose): boolean {
  return poseKeys.some((key) => Math.abs(a[key] - b[key]) > 0.004);
}

function step(m: Mascot, time: number): boolean {
  const input = inputOf(m, time);
  const target = targetPose(input);
  const dt = Math.min(time - m.lastStep, 0.1);
  m.lastStep = time;
  const left = input.still ? 0 : stepPose(m.pose, m.velocity, target, dt);
  if (input.still) Object.assign(m.pose, target);
  if (left > 0.0005 || m.dirty) draw(m);
  m.dirty = false;
  const moving =
    left > 0.002 ||
    isContinuous(input) ||
    changing(target, targetPose({ ...input, time: time + 0.15 }));
  if (!moving) m.asleepUntil = nextWake(input);
  return moving;
}

function tick(): void {
  frame = 0;
  const time = seconds();
  let busy = false;
  let wake = Number.POSITIVE_INFINITY;
  for (const m of mascots) {
    if (!m.visible) continue;
    if (pointer && layoutFor(m.options.size).lively) {
      const look = gazeAt(m.canvas.getBoundingClientRect(), pointer);
      if (look?.x !== m.look?.x || look?.y !== m.look?.y) {
        m.look = look;
        m.asleepUntil = 0;
      }
    }
    if (m.asleepUntil > time && !m.dirty) {
      wake = Math.min(wake, m.asleepUntil);
      continue;
    }
    // Small ones update less often; they have little to show.
    if (
      time - m.lastStep <
        (isBrisk(inputOf(m, time)) && layoutFor(m.options.size).lively ? 1 / 33 : 1 / 14) &&
      !m.dirty
    ) {
      busy = true;
      continue;
    }
    if (step(m, time)) busy = true;
    else wake = Math.min(wake, m.asleepUntil);
  }
  if (busy) schedule();
  else if (Number.isFinite(wake))
    timer = window.setTimeout(schedule, Math.max(0, (wake - time) * 1000));
}

/** Runs the single shared frame loop, or sleeps until the next scheduled event. */
function schedule(): void {
  window.clearTimeout(timer);
  if (frame || document.hidden) return;
  frame = requestAnimationFrame(tick);
}

const sight = new IntersectionObserver((entries) => {
  for (const entry of entries) {
    for (const m of mascots) {
      if (m.canvas !== entry.target) continue;
      m.visible = entry.isIntersecting;
      m.dirty = m.dirty || m.visible;
      m.asleepUntil = 0;
    }
  }
  schedule();
});

function onPointerMove(event: PointerEvent): void {
  pointer = { x: event.clientX, y: event.clientY };
  schedule();
}
function onPointerLeave(): void {
  pointer = null;
  for (const m of mascots) m.look = null;
  for (const m of mascots) m.asleepUntil = 0;
  schedule();
}
function onPointerDown(event: PointerEvent): void {
  const time = seconds();
  for (const m of mascots) {
    if (!m.visible || !layoutFor(m.options.size).lively) continue;
    const box = m.canvas.getBoundingClientRect();
    const size = m.options.size;
    const inside =
      Math.abs(event.clientX - (box.left + box.width / 2)) < size / 2 &&
      Math.abs(event.clientY - (box.top + box.height / 2)) < size / 2;
    if (!inside) continue;
    m.hop = { at: time, dir: Math.sin(time * 91.7) < 0 ? -1 : 1 };
    m.asleepUntil = 0;
  }
  schedule();
}
function listen(on: boolean): void {
  if (on === listening) return;
  listening = on;
  const method = on ? "addEventListener" : "removeEventListener";
  document[method]("pointermove", onPointerMove as EventListener, { passive: true });
  document[method]("pointerdown", onPointerDown as EventListener, { passive: true });
  document.documentElement[method]("pointerleave", onPointerLeave);
}
document.addEventListener("visibilitychange", () => {
  for (const m of mascots) m.dirty = true;
  schedule();
});

/** Draws a mascot into the canvas. Stops all work while it is off screen, in a closed dialog or in a hidden tab. */
export function attachMascot(
  canvas: HTMLCanvasElement,
  options: MascotOptions,
  onFail: () => void,
) {
  const context = canvas.getContext("2d");
  const m: Mascot = {
    canvas,
    context: context as CanvasRenderingContext2D,
    options,
    onFail,
    pose: { ...REST },
    velocity: { ...REST },
    visible: false,
    dirty: true,
    lastStep: seconds() - 1,
    asleepUntil: 0,
    look: null,
    hop: null,
  };
  poseKeys.forEach((key) => {
    m.velocity[key] = 0;
  });
  if (!context || !shared()) {
    onFail();
    return { update() {}, destroy() {} };
  }
  mascots.add(m);
  m.pose = { ...targetPose(inputOf(m, seconds())) };
  sight.observe(canvas);
  listen([...mascots].some((other) => layoutFor(other.options.size).lively));
  return {
    update(next: MascotOptions) {
      m.options = next;
      m.dirty = true;
      m.asleepUntil = 0;
      schedule();
    },
    destroy() {
      sight.unobserve(canvas);
      mascots.delete(m);
      if (![...mascots].some((other) => layoutFor(other.options.size).lively)) listen(false);
    },
  };
}
