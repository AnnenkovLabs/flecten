import { seeded } from "../room/geometry";

/** The small involuntary life of the eyes: blinks, darts, and typing that comes in bursts. */
export function createAttention(seed: number) {
  const random = seeded(seed);
  let blinkIn = 1.5;
  let blink = 1;
  let dartIn = 1;
  const dart = { x: 0, y: 0 };
  let burst = 0;
  let pause = 0.4;
  let strokeIn = 0;
  let hand = 0;
  const taps = [1, 1];
  return {
    dart,
    /** 0 open, 1 shut. */
    get blink(): number {
      return blink < 0.17 ? Math.sin((blink / 0.17) * Math.PI) : 0;
    },
    /** How far each hand is into a key stroke, right then left. */
    tap(side: 0 | 1): number {
      return taps[side]! < 0.11 ? Math.sin((taps[side]! / 0.11) * Math.PI) : 0;
    },
    /** A large gaze shift usually comes with a blink. */
    shifted(): void {
      if (blink > 0.5) blink = 0;
    },
    update(dt: number, typing: boolean, key: () => void): void {
      blink += dt;
      blinkIn -= dt;
      if (blinkIn <= 0) {
        blink = 0;
        // Sometimes two in a row.
        blinkIn = random() > 0.85 ? 0.24 : 2 + random() * 3.5;
      }
      dartIn -= dt;
      if (dartIn <= 0) {
        const big = random() > 0.7;
        dart.x = (random() - 0.5) * (big ? 0.7 : 0.22);
        dart.y = (random() - 0.5) * (big ? 0.4 : 0.14);
        dartIn = 0.5 + random() * 1.9;
      }
      taps[0]! += dt;
      taps[1]! += dt;
      if (!typing) return;
      if (burst > 0) {
        burst -= dt;
        strokeIn -= dt;
        if (strokeIn > 0) return;
        strokeIn = 0.07 + random() * 0.11;
        hand = random() > 0.22 ? 1 - hand : hand;
        taps[hand] = 0;
        key();
        if (burst <= 0) pause = 0.3 + random() * random() * 2;
      } else {
        pause -= dt;
        if (pause <= 0) burst = 0.5 + random() * 2;
      }
    },
  };
}
