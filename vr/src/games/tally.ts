// The count of squats as a big number in garland bulbs over the track, with a lamp for each one asked.
import { Color, Vector3 } from "three";
import { BULB, type Halos, RING } from "./halos";

/** Five bulbs across, seven down: one number per row, a bit per bulb. */
const DIGITS = [
  [14, 17, 17, 17, 17, 17, 14],
  [4, 12, 4, 4, 4, 4, 14],
  [14, 17, 1, 2, 4, 8, 31],
  [31, 2, 4, 2, 1, 17, 14],
  [2, 6, 10, 18, 31, 2, 2],
  [31, 16, 30, 1, 1, 17, 14],
  [6, 8, 16, 30, 17, 17, 14],
  [31, 1, 2, 4, 8, 8, 8],
  [14, 17, 17, 14, 17, 17, 14],
  [14, 17, 17, 15, 1, 2, 12],
];
/** Metres between bulbs. */
const PITCH = 0.2;
const WHITE = new Color(1, 0.97, 0.9);
const tone = new Color();
const at = new Vector3();

/** `bump` falls from 1 to 0 after each one counted: the bulbs jump apart and flash. */
export function drawTally(
  halos: Halos,
  centre: Vector3,
  count: number,
  target: number,
  colour: Color,
  bump: number,
  time: number,
): void {
  const text = String(count);
  const jump = bump * bump;
  const scale = 1 + 0.3 * jump;
  tone.copy(colour).lerp(WHITE, jump);
  for (let d = 0; d < text.length; d++) {
    const rows = DIGITS[Number(text[d])]!;
    const left = (d - (text.length - 1) / 2) * PITCH * 6 - PITCH * 2;
    for (let row = 0; row < 7; row++) {
      for (let col = 0; col < 5; col++) {
        if (!(rows[row]! & (16 >> col))) continue;
        at.set(
          centre.x + (left + col * PITCH) * scale,
          centre.y + (3 - row) * PITCH * scale,
          centre.z,
        );
        const twinkle = 0.9 + 0.1 * Math.sin(time * 4 + row * 2.1 + col * 1.3);
        halos.add(at, PITCH * (1.05 + 0.5 * jump), tone, twinkle, BULB);
      }
    }
  }
  for (let i = 0; i < target; i++) {
    at.set(centre.x + (i - (target - 1) / 2) * 0.19, centre.y - PITCH * 4.6, centre.z);
    const lit = i < count;
    halos.add(at, lit ? 0.11 : 0.07, lit ? colour : WHITE, lit ? 1 : 0.28, BULB);
  }
  if (bump > 0.01) halos.add(centre, 0.7 + (1 - bump) * 1.6, colour, bump * 0.8, RING);
}
