// Everything solid in a round answers a touch: steel on steel, steel on the ground, snow, the deck's
// rope, and the person's own head and hands in a wall of snow.
import { Color, type Object3D, Vector3 } from "three";
import type { Frame } from "../contracts";
import type { Effects } from "../sound/effects";
import type { Swords } from "./blade";
import { closest, THICK } from "./clash";
import { createDebris } from "./debris";
import type { Matter } from "./ground";
import type { Buzz } from "./haptics";
import { createSnow, railing } from "./snow";

const STEEL = new Color(1, 0.5, 0.12);
const WHITE_HOT = new Color(1, 0.92, 0.75);
const CHIPS: Record<Matter, Color> = {
  ice: new Color(0.55, 0.78, 1),
  wood: new Color(0.32, 0.19, 0.11),
  snow: new Color(0.62, 0.7, 0.92),
};
const SNOW = CHIPS.snow;
/** How much the view darkens with the head in the snow. */
const DIM = 0.45;
export interface Impacts {
  object: Object3D;
  /** A box of packed snow that stands there this frame, by its middle and size. */
  box(x: number, y: number, z: number, w: number, h: number, d: number): void;
  /** The person's head is in the snow this frame. */
  buried(): void;
  /** How dark the view should be, 0 to 1. */
  readonly dim: number;
  /**
   * After the round has moved; `playing` false lets everything die away. `burst` scales the flash of
   * sword on sword.
   */
  update(frame: Frame, playing: boolean, burst?: number): void;
  clear(): void;
}

interface Haptics {
  buzz(hand: number, kind: Buzz, power?: number): void;
  hum(hand: number, strength: number): void;
}

export function createImpacts(
  swords: Swords,
  effects: Effects,
  haptics: Haptics,
  origin: Vector3,
): Impacts {
  const debris = createDebris();
  const rails = railing();
  const snow = createSnow(origin);
  let head = false;
  let wasHead = false;
  let dim = 0;
  let sparks = 0;
  /** Two swords, then two hands. */
  const snowed = [false, false, false, false];
  const trod = Array.from({ length: 4 }, () => new Vector3());
  const railed = [false, false];
  const scratched = [new Vector3(), new Vector3()];
  const chipped = [0, 0];
  const point = new Vector3();
  const glow = new Color();
  const still = new Vector3();
  const motion = new Vector3();
  const found = new Vector3();
  const way = new Vector3();
  const a = new Vector3();
  const b = new Vector3();
  const pa = new Vector3();
  const pb = new Vector3();

  const rand = (spread: number): number => (Math.random() - 0.5) * spread;

  /** `carry` is how the thing that throws it up was going; a puff takes a part of it. */
  const puffs = (at: Vector3, amount: number, speed: number, size: number, carry = still): void => {
    for (let i = 0; i < amount; i++)
      debris.emit(
        "puff",
        at,
        rand(speed) + carry.x * Math.random(),
        rand(speed) + speed * 0.3 + Math.abs(carry.y) * Math.random(),
        rand(speed) + carry.z * Math.random(),
        SNOW,
        size * (0.7 + Math.random() * 0.6),
      );
    for (let i = 0; i < amount; i++)
      debris.emit(
        "chip",
        at,
        rand(speed * 2) + carry.x,
        Math.random() * speed * 1.6,
        rand(speed * 2) + carry.z,
        SNOW,
        0.02,
        at.y - 0.05,
      );
  };

  /** A sword or a hand that is in the snow this frame, at `found`, or is not. */
  const snowing = (slot: number, hand: number, inside: boolean, carry = still): void => {
    if (inside && !snowed[slot]) {
      puffs(found, 12, 1.2, 0.17, carry);
      effects.play("puff", 0.6, 0, 0.9 + Math.random() * 0.25);
      haptics.buzz(hand, "tick");
      trod[slot]!.copy(found);
    } else if (inside) {
      haptics.hum(hand, 0.12);
      if (found.distanceTo(trod[slot]!) > 0.05) {
        puffs(found, 3, 0.7, 0.14, carry);
        trod[slot]!.copy(found);
      }
    }
    snowed[slot] = inside;
  };

  /** `burst` scales how big and how bright the flash where steel meets steel is. */
  const steel = (burst: number): void => {
    const clash = swords.clash;
    const sliding = clash.touching && clash.slide > 0.12 ? Math.min(1, clash.slide / 1.5) : 0;
    if (clash.began) {
      const hard = Math.max(0, Math.min(1, (clash.impact + clash.slide * 0.4 - 0.2) / 3.5));
      for (let i = 0; i < 26 + 60 * hard; i++) {
        // Flying off along both edges, both ways, in a widening shower.
        way
          .copy(clash.along[i & 1]!)
          .multiplyScalar((i & 2 ? 1 : -1) * Math.random() * (2 + 3.5 * hard));
        debris.emit(
          "spark",
          clash.at,
          way.x + rand(3.2),
          way.y + rand(3.2) + 0.6,
          way.z + rand(3.2),
          STEEL,
          0.04 + Math.random() * 0.08,
        );
      }
      glow.copy(WHITE_HOT).multiplyScalar(burst);
      debris.emit("flash", clash.at, 0, 0, 0, glow, (0.14 + 0.2 * hard) * burst);
      effects.play("clash", 0.3 + 0.7 * hard, 0, 0.95 + Math.random() * 0.1);
      for (let hand = 0; hand < 2; hand++) {
        haptics.buzz(hand, "clash", hard);
        swords.flare(hand);
      }
    } else if (sliding > 0) {
      // A small hot spot where they rub.
      glow.copy(STEEL).multiplyScalar(burst);
      debris.emit("flash", clash.at, 0, 0, 0, glow, (0.07 + 0.05 * sliding) * burst);
      for (; sparks >= 1; sparks--) {
        way.copy(clash.along[Math.random() < 0.5 ? 0 : 1]!).multiplyScalar(rand(2.4));
        debris.emit(
          "spark",
          clash.at,
          way.x + rand(0.6),
          way.y + rand(0.6),
          way.z + rand(0.6),
          STEEL,
          0.05 + Math.random() * 0.06,
        );
      }
      for (let hand = 0; hand < 2; hand++) haptics.hum(hand, 0.1 + 0.2 * sliding);
    }
    effects.drag("grind", sliding * 0.3, 0.8 + 0.4 * sliding);
  };

  const floor = (dt: number): void => {
    let scraping = 0;
    for (let s = 0; s < 2; s++) {
      const rest = swords.resting[s]!;
      if (!rest.touching) continue;
      const last = scratched[s]!;
      const wood = rest.matter === "wood";
      if (rest.began) {
        const hard = Math.min(1, rest.speed / 5);
        for (let i = 0; i < 5 + 12 * hard; i++)
          debris.emit(
            "chip",
            rest.at,
            rand(1.8),
            0.5 + Math.random() * (0.8 + 1.4 * hard),
            rand(1.8),
            CHIPS[rest.matter],
            0.022 + Math.random() * 0.026,
            rest.at.y - 0.006,
          );
        debris.emit("flash", rest.at, 0, 0, 0, CHIPS.ice, 0.08 + 0.12 * hard);
        effects.play(wood ? "knock" : "chip", 0.25 + 0.55 * hard, 0, 0.9 + Math.random() * 0.2);
        haptics.buzz(s, hard > 0.5 ? "hit" : "tick", hard);
        last.copy(rest.at);
        continue;
      }
      const moved = rest.at.distanceTo(last);
      const speed = dt > 0 ? moved / dt : 0;
      if (moved < 0.012) continue;
      if (moved < 0.6) debris.scratch(last, rest.at);
      way.subVectors(rest.at, last).divideScalar(moved);
      for (chipped[s]! += moved * 40; chipped[s]! >= 1; chipped[s]!--)
        debris.emit(
          "chip",
          rest.at,
          way.x * 0.7 + rand(0.9),
          0.4 + Math.random() * 0.9,
          way.z * 0.7 + rand(0.9),
          CHIPS[rest.matter],
          0.016 + Math.random() * 0.018,
          rest.at.y - 0.006,
        );
      last.copy(rest.at);
      scraping = Math.max(scraping, Math.min(1, speed / 2));
      haptics.hum(s, 0.1 + 0.25 * Math.min(1, speed / 2));
    }
    effects.drag("scrape", scraping * 0.3, 0.75 + 0.5 * scraping);
  };

  /** The nearest thing of snow or wood each drawn edge and each hand runs into. */
  const through = (frame: Frame): void => {
    for (let s = 0; s < 2; s++) {
      const sword = swords.list[s]!;
      let inside = false;
      let struck = false;
      // Swept in two steps; the point nearest the hand that is in is where the edge goes in.
      for (let step = 2; sword.live && step >= 1; step--) {
        a.lerpVectors(sword.lastBase, sword.base, step / 2);
        b.lerpVectors(sword.lastTip, sword.tip, step / 2);
        for (let k = 1; k <= 5 && !inside; k++) {
          point.lerpVectors(a, b, k / 5);
          if (snow.inside(point)) {
            inside = true;
            found.copy(point);
          }
        }
        for (const rail of rails) {
          if (struck) break;
          closest(a, b, point.addVectors(rail.a, origin), way.addVectors(rail.b, origin), pa, pb);
          if (pa.distanceTo(pb) >= rail.radius + THICK / 2) continue;
          struck = true;
          if (railed[s]) continue;
          puffs(pb, 3, 0.6, 0.06);
          effects.play(rail.post ? "knock" : "puff", 0.55, 0, rail.post ? 1 : 1.6);
          haptics.buzz(s, "tick");
        }
      }
      railed[s] = struck;
      motion.subVectors(sword.tip, sword.lastTip).divideScalar(frame.dt || 1);
      snowing(s, s, inside, motion.clampLength(0, 4).multiplyScalar(0.6));
      const hand = frame.hands[s]!;
      found.setFromMatrixPosition(hand.grip);
      snowing(2 + s, s, hand.active && snow.inside(found));
    }
  };

  const face = (frame: Frame): void => {
    if (head && !wasHead) {
      found.set(0, -0.05, -0.4).applyQuaternion(frame.head.quaternion).add(frame.head.position);
      puffs(found, 10, 0.8, 0.09);
      effects.play("puff", 1, 0, 0.55);
    }
    wasHead = head;
    dim = head ? DIM : 0;
  };

  const hush = (): void => {
    effects.drag("grind", 0, 1);
    effects.drag("scrape", 0, 1);
    snowed.fill(false);
    railed[0] = railed[1] = wasHead = false;
    dim = 0;
  };

  return {
    object: debris.object,
    box: snow.box,
    buried() {
      head = true;
    },
    get dim() {
      return dim;
    },
    update(frame, playing, burst = 1) {
      sparks = Math.min(3, sparks + swords.clash.slide * 40 * frame.dt);
      if (playing) {
        steel(burst);
        floor(frame.dt);
        through(frame);
        face(frame);
      } else hush();
      snow.reset();
      head = false;
      debris.update(frame.dt);
    },
    clear() {
      hush();
      debris.clear();
      snow.reset();
    },
  };
}
