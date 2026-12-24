import { createBundle } from "../bundle";
import { createSim, type Pose } from "../sim";
import { createSkin } from "../skin";
import { HANDLE, TAIL_POINTS, tailSpecs } from "../specs";
import { createStrands, FIRST_TAIL } from "../strands";
import { createWorld, type World } from "../world";

export interface Model {
  world: World;
  step(dt: number, pose: Pose): void;
}

/** The switch for measuring: the same tails either all fully solved, or echoing eight leaders. Test page only. */
export function createPlain(count: number) {
  const tails = tailSpecs(count);
  const strands = createStrands(tails);
  const sim = createSim(strands, tails, HANDLE);
  const world = createWorld();
  const skin = createSkin(tails);
  const first = strands.start[FIRST_TAIL]! * 3;
  const points = strands.at.subarray(first, first + count * TAIL_POINTS * 3);
  const touch = strands.touch.subarray(first, first + count * TAIL_POINTS * 3);
  return {
    world,
    mesh: skin.mesh,
    reset: (pose: Pose) => sim.reset(pose),
    step(dt: number, pose: Pose): void {
      // As the product had it at first: every strap solved, at 216 Hz.
      sim.advance(dt, pose, world, Math.max(1, Math.round(dt * 216)));
      world.keep();
      skin.write(points, touch, strands, pose);
    },
  };
}

export function createEchoed(count: number) {
  const bundle = createBundle(count);
  const world = createWorld();
  const skin = createSkin(bundle.tails);
  return {
    world,
    mesh: skin.mesh,
    reset: (pose: Pose) => bundle.reset(pose),
    step(dt: number, pose: Pose): void {
      bundle.advance(dt, pose, world);
      skin.write(bundle.echo.at, bundle.echo.touch, bundle.strands, pose);
    },
  };
}
