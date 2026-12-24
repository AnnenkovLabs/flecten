import type { Frame } from "../contracts";

export type Buzz = "tick" | "hit" | "miss" | "cut" | "crunch" | "wall" | "clash";

/** [delay, strength, ms] per pulse. */
const PATTERNS: Record<Buzz, ReadonlyArray<readonly [number, number, number]>> = {
  tick: [[0, 0.25, 14]],
  hit: [[0, 0.85, 45]],
  miss: [
    [0, 0.45, 28],
    [0.09, 0.45, 28],
  ],
  // A hard front, then a tail whose strength is how good the cut was.
  cut: [
    [0, 1, 24],
    [0.024, 0.55, 30],
    [0.054, 0.3, 36],
  ],
  // The resistance of something big: it holds on, then gives.
  crunch: [
    [0, 1, 80],
    [0.08, 0.7, 45],
    [0.13, 0.35, 45],
  ],
  // Steel on steel: full strength, ringing out.
  clash: [
    [0, 1, 50],
    [0.05, 0.7, 40],
    [0.1, 0.4, 40],
    [0.16, 0.2, 40],
  ],
  wall: [
    [0, 0.35, 80],
    [0.08, 0.35, 80],
    [0.16, 0.2, 90],
  ],
};

export function createHaptics(): {
  /** `power` 0 to 1 scales the tail after the first pulse. */
  buzz(hand: number, kind: Buzz, power?: number): void;
  /** A faint trembling for as long as it is asked for each frame; a pulse already playing wins. */
  hum(hand: number, strength: number): void;
  update(frame: Frame): void;
} {
  const waiting = [0, 1].map(() => ({
    kind: "tick" as Buzz,
    age: 0,
    next: 9,
    power: 1,
    hum: 0,
  }));
  return {
    buzz(hand, kind, power = 1) {
      Object.assign(waiting[hand]!, { kind, age: 0, next: 0, power });
    },
    hum(hand, strength) {
      waiting[hand]!.hum = Math.max(waiting[hand]!.hum, strength);
    },
    update(frame) {
      for (let i = 0; i < 2; i++) {
        const slot = waiting[i]!;
        const pulses = PATTERNS[slot.kind];
        while (slot.next < pulses.length && slot.age >= pulses[slot.next]![0]) {
          const tail = slot.next > 0 ? 0.35 + 0.65 * slot.power : 1;
          const [, strength, ms] = pulses[slot.next++]!;
          frame.hands[i]!.haptic(strength * tail, ms);
        }
        if (slot.hum > 0 && slot.next >= pulses.length) frame.hands[i]!.haptic(slot.hum, 20);
        slot.hum = 0;
        slot.age += frame.dt;
      }
    },
  };
}
