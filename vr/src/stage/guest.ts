import type * as Three from "three";
import type { guestMedia } from "./guest-media";
import type { guestTime } from "./guest-time";
import type { Limits, StepInput } from "./protocol";
import type { createSerializer } from "./serialize";
import type { stackLine } from "./stack-line";

interface Parts {
  serializer: typeof createSerializer;
  time: typeof guestTime;
  media: typeof guestMedia;
  stackLine: typeof stackLine;
}

// Runs inside QuickJS, shipped there with Function.prototype.toString(): reference nothing outside its own body.
export function guestRuntime(THREE: typeof Three, parts: Parts, limits: Limits) {
  const scene = new THREE.Group();
  const frames: ((seconds: number, delta: number) => void)[] = [];
  const clock = parts.time(THREE, limits);
  let media: ReturnType<typeof guestMedia>;
  let serialize: () => any;
  let errors: string[] = [];
  let began = 0;
  let last = 0;

  const quiet = () => {};
  Object.assign(globalThis, {
    THREE,
    scene,
    console: { log: quiet, info: quiet, warn: quiet, error: quiet, debug: quiet },
    say: clock.say,
    wait: clock.wait,
    move: clock.move,
    all: clock.all,
    onFrame(fn: (seconds: number, delta: number) => void) {
      if (typeof fn !== "function") throw new TypeError("onFrame(fn) expects a function");
      frames.push(fn);
    },
  });

  /** Reports a throwing callback once; returns false so the caller can drop it. */
  const call = (where: string, fn: () => void) => {
    try {
      fn();
      return true;
    } catch (error: any) {
      const at = parts.stackLine(String(error?.stack));
      errors.push(`${where}: ${error?.name}: ${error?.message}${at ? ` (line ${at.line})` : ""}`);
      return false;
    }
  };

  return {
    /** Called once, before the author's code, with the names of the pictures it may show. */
    start(seconds: number, pictures: string) {
      began = last = seconds;
      media = parts.media(THREE, scene, clock, limits, JSON.parse(pictures), parts.stackLine);
      serialize = parts.serializer(THREE, scene, limits, media.steps);
      const { text, code, picture, step } = media;
      Object.assign(globalThis, { text, code, picture, step });
    },
    /** First half of a frame: input and time. The host then runs pending promise jobs. */
    advance(seconds: number, input: string) {
      errors = [];
      const { selects, said, home } = JSON.parse(input) as StepInput;
      for (const [id, x, y, z] of home) {
        const object = scene.getObjectById(id);
        if (!object) continue;
        const [hx, hy, hz] = object.userData.home ?? [0, 0, 0];
        // Only an object the author has not moved follows the stage's layout.
        if (
          Math.hypot(object.position.x - hx, object.position.y - hy, object.position.z - hz) > 1e-6
        )
          continue;
        object.position.set(x, y, z);
        object.userData.home = [x, y, z];
      }
      for (const id of selects) {
        let object: Three.Object3D | null | undefined = scene.getObjectById(id);
        while (object && !object.userData.onSelect) object = object.parent;
        const target = object;
        if (target && !call("onSelect", () => target.userData.onSelect()))
          delete target.userData.onSelect;
      }
      clock.advance(seconds - began, said);
      const delta = Math.min(0.1, seconds - last);
      last = seconds;
      for (let i = 0; i < frames.length; i++) {
        if (!call("onFrame", () => frames[i]!(seconds - began, delta))) frames.splice(i--, 1);
      }
    },
    /** Second half: what changed. */
    frame(): [string, ArrayBuffer[]] {
      const { nodes, removed, buffers } = serialize();
      const busy = clock.moving().map((object) => object.id);
      const animated = frames.length > 0 || clock.pending();
      return [
        JSON.stringify({
          animated,
          errors,
          nodes,
          removed,
          busy,
          says: clock.take(),
          unshown: media.unshown(),
        }),
        buffers,
      ];
    },
  };
}
