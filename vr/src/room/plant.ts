import { CatmullRomCurve3, SphereGeometry, TubeGeometry, Vector3 } from "three";
import type { Builder } from "./builder";
import { lathe, seeded } from "./geometry";

const GREENS = [0x679663, 0x83a866, 0x548663];

/** A rounded paddle leaf, gently cupped, with its midrib along x from the stem. */
function leaf(size: number): SphereGeometry {
  const geometry = new SphereGeometry(1, 7, 4);
  geometry.scale(0.075 * size, 0.006 * size, 0.055 * size);
  const p = geometry.getAttribute("position");
  for (let k = 0; k < p.count; k++) {
    const x = p.getX(k) / (0.075 * size);
    // A pointed tip and a shallow fold.
    p.setXYZ(
      k,
      p.getX(k),
      p.getY(k) + (Math.abs(p.getZ(k)) * 0.35 - x * x * 0.012 * size),
      p.getZ(k) * (1 - 0.35 * Math.max(0, x)),
    );
  }
  geometry.computeVertexNormals();
  geometry.translate(0.07 * size, 0, 0);
  return geometry;
}

export function plant(
  builder: Builder,
  at: readonly [number, number, number],
  size: number,
  seed: number,
): void {
  const random = seeded(seed);
  const [x, base, z] = at;
  builder.add(
    lathe(
      [
        [0, 0],
        [0.095, 0],
        [0.138, 0.19],
        [0.158, 0.198],
        [0.158, 0.232],
        [0.13, 0.235],
        [0.122, 0.2],
        [0, 0.205],
      ].map(([r, y]) => [r! * size, y! * size] as const),
      32,
    ),
    { color: 0xc67a5a, at: [x, base, z] },
  );
  for (let i = 0; i < 19; i++) {
    const angle = i * 2.4 + random();
    const reach = (0.05 + random() * 0.18) * size;
    const height = (0.3 + random() * 0.46) * size;
    const tip = new Vector3(
      x + Math.cos(angle) * reach,
      base + height,
      z + Math.sin(angle) * reach,
    );
    const stem = new CatmullRomCurve3([
      new Vector3(x, base + 0.19 * size, z),
      new Vector3((x + tip.x) / 2, base + height * 0.88, (z + tip.z) / 2),
      tip,
    ]);
    builder.add(new TubeGeometry(stem, 6, 0.0055 * size, 4), { color: 0x557348 });
    builder.add(leaf(size * (0.75 + random() * 0.45)), {
      color: GREENS[i % 3]!,
      at: [tip.x, tip.y, tip.z],
      turn: [(random() - 0.5) * 0.6, -angle, -0.15 - random() * 0.35],
      shade: (p) => (Math.abs(p.z) < 0.006 * size ? 1.25 : 1),
    });
  }
}

/** A pot on three cords with vines trailing out of it. */
export function hangingPlant(
  builder: Builder,
  at: readonly [number, number, number],
  ceiling: number,
): void {
  const random = seeded(53);
  const [x, y, z] = at;
  builder.add(
    lathe(
      [
        [0, 0],
        [0.07, 0.008],
        [0.11, 0.07],
        [0.105, 0.13],
        [0.118, 0.14],
        [0.09, 0.142],
        [0.085, 0.11],
        [0, 0.11],
      ],
      32,
    ),
    { color: 0xd6c6ae, at: [x, y, z] },
  );
  const hook = new Vector3(x, ceiling - 0.13, z);
  for (let i = 0; i < 3; i++) {
    const a = (i / 3) * Math.PI * 2 + 0.5;
    const rim = new Vector3(x + Math.cos(a) * 0.108, y + 0.135, z + Math.sin(a) * 0.108);
    builder.add(new TubeGeometry(new CatmullRomCurve3([rim, hook]), 2, 0.003, 4), {
      color: 0x6f5540,
    });
  }
  for (let i = 0; i < 7; i++) {
    const a = i * 2.4 + random();
    const out = 0.1 + random() * 0.07;
    const drop = 0.08 + random() * 0.42;
    const vine = new CatmullRomCurve3([
      new Vector3(x, y + 0.13, z),
      new Vector3(x + Math.cos(a) * out, y + 0.18, z + Math.sin(a) * out),
      new Vector3(
        x + Math.cos(a) * (out + 0.04),
        y + 0.06 - drop * 0.4,
        z + Math.sin(a) * (out + 0.04),
      ),
      new Vector3(x + Math.cos(a) * (out + 0.02), y - drop, z + Math.sin(a) * (out + 0.02)),
    ]);
    builder.add(new TubeGeometry(vine, 9, 0.0028, 3), { color: 0x557348 });
    for (let k = 1; k <= 4; k++) {
      const p = vine.getPoint(0.24 + (k / 4) * 0.76);
      builder.add(leaf(0.56 + random() * 0.24), {
        color: GREENS[(i + k) % 3]!,
        at: [p.x, p.y, p.z],
        turn: [(random() - 0.5) * 1.2, random() * 6.3, -0.6 - random() * 0.5],
      });
    }
  }
}
