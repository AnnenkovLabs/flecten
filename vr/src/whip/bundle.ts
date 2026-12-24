import { createEcho, type Echo } from "./echo";
import { createSim, type Pose, type Sim } from "./sim";
import { HANDLE, LEADERS, leaderStraps, TAIL_POINTS, TAILS, type Tail, tailSpecs } from "./specs";
import { createStrands, FIRST_TAIL, type Strands } from "./strands";
import { CONTACT } from "./touching";
import type { World } from "./world";

/** How long the coil's shape takes to leave the tails when the whip is picked up, seconds. */
const CARRY = 0.35;

/** The moving part of the whip: the solved neck, loop and leaders, and the tails that echo them. */
export interface Bundle {
  readonly tails: readonly Tail[];
  readonly strands: Strands;
  readonly echo: Echo;
  /** Straight out from the handle. */
  reset(pose: Pose): void;
  /** The strands were just placed by hand: take them up from there, on the table. */
  lay(pose: Pose, world: World): void;
  advance(dt: number, pose: Pose, world: World): void;
  /** The visible tails were just placed by hand: let go of that shape gradually. */
  arranged(): void;
}

export function createBundle(count = TAILS): Bundle {
  const tails = tailSpecs(count);
  const straps = leaderStraps();
  const strands = createStrands(straps);
  // A leader stands for a dozen tails, so leaders keep a bundle's width apart.
  const sim: Sim = createSim(strands, straps, HANDLE, 0.034);
  const echo = createEcho(tails, LEADERS);
  const boost = new Float64Array(LEADERS);
  let time = 0;
  let last: Pose | undefined;
  let dt = 0;
  let fan = 0;
  const laid = new Float64Array(echo.at.length);
  let carried = 1;
  /** Mix the laid shape, hung from where the root is now, into what the echo built. */
  function carry(step: number): void {
    carried = Math.min(1, carried + step / CARRY);
    const k = carried * carried * (3 - 2 * carried);
    const { at } = echo;
    for (let root = 0; root < at.length; root += TAIL_POINTS * 3) {
      for (let n = root + 3; n < root + TAIL_POINTS * 3; n++) {
        const from = laid[n]! - laid[root + ((n - root) % 3)]! + at[root + ((n - root) % 3)]!;
        at[n] = from + (at[n]! - from) * k;
      }
    }
  }
  const record = (left: number): void => echo.record(strands, time - left);

  return {
    tails,
    strands,
    echo,
    reset(pose) {
      carried = 1;
      sim.reset(pose);
      boost.fill(0);
      echo.reset(strands, pose, time);
      last = { ...pose };
    },
    lay(pose, world) {
      sim.sync(pose);
      boost.fill(0);
      echo.reset(strands, pose, time, world);
      last = { ...pose };
    },
    arranged() {
      laid.set(echo.at);
      carried = 0;
    },
    advance(seconds, pose, world) {
      dt = Math.min(seconds, 1 / 36);
      if (dt <= 0) return;
      time += dt;
      // Work follows energy: how fast the strands and the hand are going decides the substeps.
      const hand = last
        ? Math.hypot(pose.x - last.x, pose.y - last.y, pose.z - last.z) / dt +
          (Math.hypot(pose.ax - last.ax, pose.ay - last.ay, pose.az - last.az) / dt) * 0.3
        : 0;
      const energy = Math.max(sim.speed, hand * 2);
      const steps =
        energy < 0.25
          ? 1
          : Math.min(
              4,
              Math.max(Math.ceil(dt * 144 - 0.01), energy < 1.5 ? 2 : energy < 5 ? 3 : 4),
            );
      if (last) Object.assign(last, pose);
      else last = { ...pose };
      sim.advance(dt, pose, world, steps, record);
      // Spreads quickly, gathers slowly.
      const swing = Math.min(1, Math.max(0, (sim.speed - 1.5) / 7));
      fan += (swing - fan) * (1 - Math.exp(-dt * (swing > fan ? 16 : 4)));
      echo.build(strands, pose, world, time, dt, fan);
      if (carried < 1) carry(dt);
      world.keep();
      // The leaders under a blow are solved harder for a moment.
      for (let c = 0; c < echo.found; c++)
        boost[tails[echo.contacts[c * CONTACT + 1]!]!.leaders[0]!] = 0.12;
      for (let l = 0; l < LEADERS; l++) {
        strands.boost[FIRST_TAIL + l] = boost[l]! > 0 ? 2 : 0;
        boost[l] = boost[l]! - dt;
      }
    },
  };
}
