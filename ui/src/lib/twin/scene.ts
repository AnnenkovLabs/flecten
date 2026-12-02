import { type TwinEmotion, type TwinPrivacy, TwinRig, type TwinState } from "./pose";
import { TWIN_FALLING_MS, TWIN_PLEADING_MS, type TwinPowerVisual } from "./power";
import { createTwinRenderer } from "./renderer";

/** One visible canvas, with no model calls or work scheduled outside its lifetime. */
export function createTwinScene(
  canvas: HTMLCanvasElement,
  interactive: boolean,
  fallback: (shown: boolean) => void,
) {
  const rig = new TwinRig();
  const motion = matchMedia("(prefers-reduced-motion: reduce)");
  let renderer: ReturnType<typeof createTwinRenderer> | undefined;
  let visible = false;
  let paused = false;
  let animated = false;
  let lost = false;
  let disposed = false;
  let frame = 0;
  let last = 0;
  let count = 0;
  let quality = 1;
  let width = canvas.clientWidth;
  let learningFrame: number | undefined;
  let completionFrame: number | undefined;
  let power: TwinPowerVisual = { phase: "enabled", since: 0 };
  const still = () => paused || motion.matches || (!interactive && !animated);
  const shown = () => visible && !document.hidden && width > 0 && !lost && !disposed;

  function stop(): void {
    cancelAnimationFrame(frame);
    frame = 0;
    last = 0;
    canvas.dataset.active = "false";
  }

  function draw(now: number): void {
    frame = 0;
    if (!shown()) {
      stop();
      return;
    }
    if (last && now - last < 1000 / 24) {
      frame = requestAnimationFrame(draw);
      return;
    }
    const elapsed = last ? now - last : 1000 / 24;
    if (last && elapsed > 100 && quality > 0.5) quality = Math.max(0.5, quality * 0.9);
    last = now;
    try {
      renderer ??= createTwinRenderer(canvas);
      const powerElapsed = Math.max(0, now - power.since) / 1000;
      const pose = rig.frame(elapsed / 1000, still(), learningFrame, completionFrame, {
        phase: power.phase,
        elapsed: still()
          ? power.phase === "falling"
            ? TWIN_FALLING_MS / 1000
            : power.phase === "pleading"
              ? TWIN_PLEADING_MS / 2000
              : powerElapsed
          : powerElapsed,
      });
      // ponytail: size-adaptive supersampled framebuffer capped at 640px and 24fps; quality adapts if slow.
      const dpr = Math.min(devicePixelRatio || 1, 2);
      const scale = width <= 160 ? Math.max(dpr, 3) : Math.min(dpr, 1.5);
      const resolution = Math.max(Math.min(64, width), Math.min(640, width * scale) * quality);
      renderer.render(pose, resolution);
      canvas.dataset.renderer = "webgl";
      canvas.dataset.frame = String(++count);
      canvas.dataset.yaw = String(pose.uYaw);
      canvas.dataset.look = String(pose.uLook);
      canvas.dataset.seated = String(rig.seated);
      canvas.dataset.privacy = rig.privacy;
      canvas.dataset.cover = String(pose.uCover ?? [0, 0]);
      canvas.dataset.power = power.phase;
      canvas.dataset.powerElapsed = String(powerElapsed);
      canvas.dataset.tears = String(pose.uTears ?? 0);
      canvas.dataset.desaturate = String(pose.uGrey ?? 0);
      canvas.dataset.hearts = String(pose.uHearts ?? 0);
      fallback(false);
    } catch (error) {
      renderer?.dispose();
      renderer = undefined;
      lost = true;
      canvas.dataset.renderer = "fallback";
      canvas.dataset.error = error instanceof Error ? error.message : String(error);
      fallback(true);
      stop();
      return;
    }
    const animate = !still() && power.phase !== "disabled";
    canvas.dataset.active = String(animate);
    if (animate) frame = requestAnimationFrame(draw);
    else last = 0;
  }

  function wake(): void {
    if (!shown()) {
      stop();
      return;
    }
    if (!frame) frame = requestAnimationFrame(draw);
  }

  function visibility(): void {
    if (!shown()) stop();
    else wake();
  }

  function contextLost(event: Event): void {
    event.preventDefault();
    lost = true;
    canvas.dataset.renderer = "fallback";
    canvas.dataset.error = "WebGL context lost";
    fallback(true);
    stop();
  }

  function contextRestored(): void {
    renderer?.dispose(false);
    renderer = undefined;
    lost = false;
    delete canvas.dataset.error;
    wake();
  }

  const intersection = new IntersectionObserver(([entry]) => {
    visible = entry?.isIntersecting ?? false;
    visibility();
  });
  const resize = new ResizeObserver(([entry]) => {
    const nextWidth = entry?.contentRect.width ?? 0;
    if (width === nextWidth) return;
    width = nextWidth;
    wake();
  });
  intersection.observe(canvas);
  resize.observe(canvas);
  document.addEventListener("visibilitychange", visibility);
  motion.addEventListener("change", visibility);
  canvas.addEventListener("webglcontextlost", contextLost);
  canvas.addEventListener("webglcontextrestored", contextRestored);
  canvas.dataset.renderer = "pending";
  canvas.dataset.active = "false";

  let drag: { id: number; x: number; distance: number } | undefined;
  return {
    power(value: TwinPowerVisual): void {
      if (power.phase === value.phase && power.since === value.since) return;
      power = value;
      if (power.phase !== "enabled") {
        drag = undefined;
        rig.reset();
      }
      stop();
      wake();
    },
    set(state: TwinState, emotion: TwinEmotion, frame?: number, completion?: number): void {
      rig.set(state, emotion);
      learningFrame = frame;
      completionFrame = completion;
      canvas.dataset.emotion = emotion;
      canvas.dataset.state = state;
      wake();
    },
    pause(value: boolean): void {
      paused = value;
      stop();
      wake();
    },
    animate(value: boolean): void {
      if (animated === value) return;
      animated = value;
      stop();
      wake();
    },
    seat(value: boolean): void {
      if (rig.seated === value) return;
      rig.setSeated(value);
      canvas.dataset.seated = String(value);
      wake();
    },
    hover(value: boolean): void {
      rig.setHovered(value);
      wake();
    },
    privacy(value: TwinPrivacy): void {
      if (rig.privacy === value) return;
      rig.setPrivacy(value);
      canvas.dataset.privacy = value;
      wake();
    },
    lookAt(clientX: number, clientY: number, range = 300): void {
      if (power.phase !== "enabled") return;
      const rect = canvas.getBoundingClientRect();
      if (rect.width <= 0 || rect.height <= 0) return;
      const cx = rect.left + rect.width * 0.5;
      const cy = rect.top + rect.height * 0.42;
      const nx = Math.tanh((clientX - cx) / range);
      const ny = Math.tanh((cy - clientY) / range);
      rig.look(nx, ny);
      wake();
    },
    resetLook(): void {
      rig.look(0, 0);
      wake();
    },
    poke(): void {
      if (power.phase !== "enabled") return;
      rig.greet();
      wake();
    },
    point(event: PointerEvent): void {
      if (power.phase !== "enabled") return;
      const rect = canvas.getBoundingClientRect();
      rig.look(
        ((event.clientX - rect.left) / rect.width) * 2 - 1,
        1 - ((event.clientY - rect.top) / rect.height) * 2,
      );
      if (drag?.id === event.pointerId) {
        const dx = event.clientX - drag.x;
        drag.distance += Math.abs(dx);
        drag.x = event.clientX;
        rig.turn((dx / Math.max(1, rect.width)) * Math.PI * 2);
      }
      wake();
    },
    down(event: PointerEvent): void {
      if (power.phase !== "enabled") return;
      if (event.button !== 0) return;
      drag = { id: event.pointerId, x: event.clientX, distance: 0 };
      (event.currentTarget as HTMLElement).setPointerCapture(event.pointerId);
    },
    up(event: PointerEvent): void {
      if (power.phase !== "enabled") return;
      if (!drag || drag.id !== event.pointerId) return;
      if (drag.distance < 6) rig.greet();
      drag = undefined;
      wake();
    },
    leave(): void {
      if (!drag) rig.look(0, 0);
      wake();
    },
    cancel(): void {
      drag = undefined;
      rig.look(0, 0);
      wake();
    },
    key(event: KeyboardEvent): void {
      if (power.phase !== "enabled") return;
      switch (event.key) {
        case "ArrowLeft":
          rig.turn(-0.25);
          break;
        case "ArrowRight":
          rig.turn(0.25);
          break;
        case "ArrowUp":
          rig.look(0, 0.7);
          break;
        case "ArrowDown":
          rig.look(0, -0.7);
          break;
        case "Home":
          rig.reset();
          break;
        case " ":
        case "Enter":
          rig.greet();
          break;
        default:
          return;
      }
      event.preventDefault();
      wake();
    },
    dispose(): void {
      disposed = true;
      stop();
      intersection.disconnect();
      resize.disconnect();
      document.removeEventListener("visibilitychange", visibility);
      motion.removeEventListener("change", visibility);
      canvas.removeEventListener("webglcontextlost", contextLost);
      canvas.removeEventListener("webglcontextrestored", contextRestored);
      renderer?.dispose();
    },
  };
}
