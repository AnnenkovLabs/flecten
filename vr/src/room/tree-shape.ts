/** Where the fairy lights and glass balls sit, shared by the needles they light and the things themselves. */
import { Color, Vector3 } from "three";
import { seeded } from "./geometry";
import { TREE } from "./layout";

export interface TreeSpot {
  at: Vector3;
  color: Color;
  /** Lights breathe in turns by group. */
  group: number;
}

/** A spiral around the crown, `inset` of the way out to the branch tips. */
function spiral(
  count: number,
  turns: number,
  inset: number,
  seed: number,
  colors: number[],
): TreeSpot[] {
  const random = seeded(seed);
  return Array.from({ length: count }, (_, i) => {
    // More of them low down, where the crown is wide.
    const k = 1 - Math.sqrt(1 - (i + 0.5) / count) * 0.985;
    const around = k * turns * Math.PI * 2 + (random() - 0.5) * 0.9 + seed;
    const radius = TREE.radius * (1 - k * 0.86) * inset * (0.9 + random() * 0.2);
    const y = 0.4 + k * (TREE.height - 0.55) - 0.3 * radius + (random() - 0.5) * 0.04;
    return {
      at: new Vector3(TREE.x + Math.cos(around) * radius, y, TREE.z + Math.sin(around) * radius),
      color: new Color(colors[i % colors.length]!),
      group: i % 4,
    };
  });
}

let lights: TreeSpot[] | undefined;
export function treeLights(): TreeSpot[] {
  lights ??= spiral(84, 7.3, 0.9, 3, [0xffc06a, 0xffc06a, 0xffd79a, 0xff9a62, 0xc9b0ff]);
  return lights;
}

export function treeBaubles(): TreeSpot[] {
  return spiral(30, 4.7, 0.98, 11, [0xc23a3f, 0xd9a441, 0x8a6bd1, 0xc23a3f, 0xe8e2da, 0x3f8f7a]);
}
