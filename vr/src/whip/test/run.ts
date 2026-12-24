import type { Object3D } from "three";
import type { Mate } from "../../contracts";
import { createWhip } from "../index";
import { createHandScript, STILL, swingKeys } from "./hand";
import { createTarget } from "./target";

export interface Host {
  surface: Object3D;
  hit(): void;
}

export type Stand = Pick<
  ReturnType<typeof createTarget>,
  "root" | "turnBack" | "swat" | "cushions" | "update" | "log"
>;

/** The real teammate, moved by the room; its blows are written down like the stand-in's. */
export function teammate(mate: Mate, update: () => void): Stand {
  const log: Stand["log"] = [];
  return {
    log,
    root: mate.root,
    cushions: mate.cushions as Stand["cushions"],
    turnBack: (on) => mate.turnBack(on),
    swat(at, velocity) {
      const landed = mate.swat(at, velocity);
      if (landed)
        log.push({
          speed: velocity.length(),
          side:
            at.distanceTo(mate.cushions[0]!.center) < at.distanceTo(mate.cushions[1]!.center)
              ? 0
              : 1,
        });
      return landed;
    },
    update,
  };
}

/** A player with its own hand and clock, so the sound render can start from scratch. */
export function createRun(host: Host, context: BaseAudioContext, mate: Stand = createTarget()) {
  const script = createHandScript();
  const whip = createWhip({
    audio: context as AudioContext,
    surface: host.surface,
    secrets: ["globe"],
    project: () => "test",
    mate,
    message: () => {},
    hit: () => host.hit(),
  });
  let keys = [STILL, STILL];
  let since = 0;
  function step(dt = 1 / 72): void {
    script.frame.time += dt;
    script.frame.dt = dt;
    script.follow(keys, script.frame.time - since);
    mate.update(dt);
    whip.update(script.frame, false);
  }
  return {
    whip,
    mate,
    script,
    step,
    /** Reach down to the coil, squeeze, lift and hold still. */
    take(): void {
      keys = [
        [0, 0.65, 0.78, -0.53, -0.05, 0.1, -1],
        [1, 0.65, 0.78, -0.53, -0.05, 0.1, -1],
      ];
      since = script.frame.time;
      step();
      script.right.grab = 1;
      step();
      keys = [
        [0, 0.65, 0.78, -0.53, -0.05, 0.1, -1],
        [0.7, ...STILL.slice(1)] as unknown as typeof STILL,
      ];
      since = script.frame.time;
    },
    /** Bring the hand back to where a stroke starts. */
    ready(): void {
      const [, x, y, z, ax, ay, az] = keys[keys.length - 1]!;
      keys = [[0, x, y, z, ax, ay, az], [0.6, ...STILL.slice(1)] as unknown as typeof STILL];
      since = script.frame.time;
    },
    swing(power: number): void {
      keys = swingKeys(power);
      since = script.frame.time;
    },
    release(): void {
      script.right.grab = 0;
    },
  };
}
