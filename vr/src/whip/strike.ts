import { Vector3 } from "three";
import type { Frame, Hand, Mate } from "../contracts";
import type { Sound } from "./sound";
import { SEGMENTS, TAIL_POINTS } from "./specs";
import { CONTACT } from "./touching";

/** Turns the contacts of the tails into blows on the cushions, sound and haptics. */

/** Contacts are gathered this long before the cushion is told. */
const GATHER = 0.026;
const AGAIN = 0.18;
const SENTENCE_EVERY = 20;
const GRAINS = 12;

export interface Strikes {
  update(
    frame: Frame,
    points: Float64Array,
    contacts: Float64Array,
    found: number,
    hand: Hand | undefined,
  ): void;
  /** No tails are moving: let the air and the trembling in the hand die. */
  calm(frame: Frame): void;
}

export interface StrikeHost {
  mate: Pick<Mate, "swat" | "cushions">;
  sound: Sound;
  hit(): void;
}

export function createStrikes({ mate, sound, hit }: StrikeHost): Strikes {
  const blows = [0, 1].map(() => ({
    open: -1,
    ready: 0,
    count: 0,
    velocity: new Vector3(),
    point: new Vector3(),
  }));
  const rest = [new Vector3(), new Vector3()];
  const landed = new Map<number, number>();
  const centre = new Vector3();
  const point = new Vector3();
  let grains = 0;
  let lastBlow = -10;
  let strength = 0;
  let lastHit = -SENTENCE_EVERY;
  let shaking = 0;
  let holder: Hand | undefined;
  let pulse = 0;
  // Speed of the bundle's tips, for the air and the crack.
  const tips: Float64Array = new Float64Array(30 * 3);
  let peak = 0;
  /** The fastest the tips went lately, fading; spent by a blow. */
  let swung = 0;
  let cracked = 0;
  let touched = false;
  let seen = false;

  /** The cushions still swinging are felt in the hand. */
  function tremble(frame: Frame): void {
    let amount = 0;
    mate.cushions.forEach((cushion, i) => {
      const still = rest[i];
      if (!still) return;
      if (shaking <= 0 || still.distanceTo(cushion.center) > 0.2) still.copy(cushion.center);
      else still.lerp(cushion.center, 1 - Math.exp(-frame.dt * 2.5));
      const off = cushion.center.distanceTo(still);
      amount = Math.max(amount, off / 0.022);
    });
    shaking -= frame.dt;
    const fade = Math.min(1, Math.max(0, shaking / 0.3));
    pulse -= frame.dt;
    if (holder && shaking > 0 && pulse <= 0) {
      const power = Math.min(1, amount) * fade * strength * 0.6;
      if (power > 0.04) holder.haptic(power, 18);
      pulse = 0.045;
    }
  }

  function air(frame: Frame, points: Float64Array): void {
    let speed = 0;
    let fastest = 0;
    centre.set(0, 0, 0);
    const tails = points.length / (TAIL_POINTS * 3);
    const every = Math.max(1, Math.floor(tails / 30));
    let n = 0;
    for (let t = 0; t < tails && n < 30; t += every, n++) {
      const k = (t * TAIL_POINTS + SEGMENTS) * 3;
      const moved =
        Math.hypot(
          points[k]! - tips[n * 3]!,
          points[k + 1]! - tips[n * 3 + 1]!,
          points[k + 2]! - tips[n * 3 + 2]!,
        ) / frame.dt;
      tips[n * 3] = points[k]!;
      tips[n * 3 + 1] = points[k + 1]!;
      tips[n * 3 + 2] = points[k + 2]!;
      // A jump of tracking is not speed.
      const real = seen && moved < 30 ? moved : 0;
      speed += real;
      if (real > fastest) {
        fastest = real;
        point.set(points[k]!, points[k + 1]!, points[k + 2]!);
      }
      centre.x += points[k]!;
      centre.y += points[k + 1]!;
      centre.z += points[k + 2]!;
    }
    seen = true;
    speed /= n;
    swung = Math.max(speed, swung * Math.exp(-frame.dt * 4));
    centre.divideScalar(n);
    sound.air(centre, speed);
    // A fast swing that dies without meeting anything cracks.
    cracked -= frame.dt;
    if (speed > peak) peak = speed;
    if (peak > 9 && speed < peak * 0.55) {
      if (!touched && cracked <= 0) {
        sound.crack(point, fastest + peak);
        holder?.haptic(0.35, 20);
        cracked = 0.35;
      }
      peak = speed;
      touched = false;
    } else if (speed < 1.5) {
      peak = 0;
      touched = false;
    }
  }

  return {
    update(frame, points, contacts, found, hand) {
      if (frame.dt <= 0) return;
      holder = hand;
      const now = frame.time;
      let hardest = 0;
      let first = -1;
      for (let i = 0; i < found; i++) {
        const c = i * CONTACT;
        const cushion = contacts[c]!,
          tail = contacts[c + 1]!,
          speed = contacts[c + 2]!;
        touched = true;
        // The flurry of a blow, or a new landing fast enough to slap: tails twitching where they lie are silent.
        if ((landed.get(tail) ?? 0) <= now && speed > (now - lastBlow < 0.07 ? 0.7 : 3.2)) {
          landed.set(tail, now + 0.3);
          if (now - lastBlow > 0.3) grains = 0;
          // In the flurry a glancing tail still slaps as hard as the swing that threw it.
          if (grains++ < GRAINS)
            sound.grain(
              contacts[c + 3]!,
              now - lastBlow < 0.07 ? Math.max(speed, strength * 7) : speed,
            );
        }
        const blow = blows[cushion]!;
        if (now < blow.ready) continue;
        if (blow.open < 0) blow.open = now;
        blow.count++;
        blow.velocity.x += contacts[c + 7]!;
        blow.velocity.y += contacts[c + 8]!;
        blow.velocity.z += contacts[c + 9]!;
        blow.point.x += contacts[c + 4]!;
        blow.point.y += contacts[c + 5]!;
        blow.point.z += contacts[c + 6]!;
        if (speed > hardest) {
          hardest = speed;
          first = c;
        }
      }
      // The weight is heard the moment the first of them arrive. A rebound just after does not count again.
      // One blow for each swing: what bounces back has no swing behind it.
      if (hardest > 1.3 && swung > 4.5 && now - lastBlow > 0.18) {
        // How fast the bundle came, and how many of its tails.
        const arrives =
          Math.min(1, Math.max(0.04, (Math.max(swung, hardest * 0.55) - 5.5) / 10)) ** 0.7 *
          (0.6 + 0.4 * Math.min(1, found / 5));
        lastBlow = now;
        swung = 0;
        strength = arrives;
        point.set(contacts[first + 4]!, contacts[first + 5]!, contacts[first + 6]!);
        sound.blow(point, strength, contacts[first + 3]!);
        holder?.haptic(0.25 + 0.75 * strength, 22 + 50 * strength);
        pulse = 0.07;
      }
      for (const blow of blows) {
        if (blow.open < 0 || now - blow.open < GATHER) continue;
        const { count } = blow;
        blow.velocity.divideScalar(count).multiplyScalar(0.45 + 0.55 * Math.min(1, count / 14));
        blow.point.divideScalar(count);
        if (count >= 2 && blow.velocity.length() > 1.5 && mate.swat(blow.point, blow.velocity)) {
          shaking = 0.9;
          if (now - lastHit >= SENTENCE_EVERY) {
            lastHit = now;
            hit();
          }
        }
        blow.open = -1;
        blow.count = 0;
        blow.ready = now + AGAIN;
        blow.velocity.set(0, 0, 0);
        blow.point.set(0, 0, 0);
      }
      air(frame, points);
      tremble(frame);
    },
    calm(frame) {
      seen = false;
      peak = 0;
      holder = undefined;
      sound.air(centre, 0);
      tremble(frame);
    },
  };
}
