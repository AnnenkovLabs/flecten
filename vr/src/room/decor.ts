import {
  CatmullRomCurve3,
  CircleGeometry,
  CylinderGeometry,
  TorusGeometry,
  TubeGeometry,
  Vector3,
} from "three";
import type { Builder } from "./builder";
import { softBox, steps, surface } from "./geometry";
import { BULBS, CEILING, CLOCK, CORNER, FAR_YAW, FIREPLACE, onFarWall, WINDOW } from "./layout";
import { hangingPlant } from "./plant";

/** Small prints: hills at dusk, a sprig of leaves, a low moon over water. Hung a touch crooked. */
function picture(
  builder: Builder,
  at: [number, number, number],
  yaw: number,
  size: number,
  print: 0 | 1 | 2,
  tilt: number,
): void {
  const place = (dx: number, dy: number, dz: number): [number, number, number] => {
    const rx = dx * Math.cos(tilt) - dy * Math.sin(tilt);
    const ry = dx * Math.sin(tilt) + dy * Math.cos(tilt);
    return [
      at[0] + (Math.cos(yaw) * rx + Math.sin(yaw) * dz) * size,
      at[1] + ry * size,
      at[2] + (Math.cos(yaw) * dz - Math.sin(yaw) * rx) * size,
    ];
  };
  const turn: [number, number, number] = [0, yaw, tilt];
  const box = (
    w: number,
    h: number,
    d: number,
    color: number,
    where: [number, number, number],
  ): void =>
    builder.add(softBox(w * size, h * size, d * size, 0.008, 2), { color, at: where, turn });
  box(0.4, 0.5, 0.03, 0x5a3c2b, place(0, 0, 0));
  box(0.33, 0.43, 0.008, 0xece2cf, place(0, 0, 0.014));
  const disc = (
    r: number,
    dx: number,
    dy: number,
    color: number,
    layer = 0,
    sweep = Math.PI * 2,
    squash = 1,
  ): void =>
    builder.add(new CircleGeometry(r * size, 32, 0, sweep).scale(1, squash, 1), {
      color,
      at: place(dx, dy, 0.019 + layer * 0.001),
      turn,
    });
  if (print === 0) {
    disc(0.05, 0.05, 0.07, 0xf0ad60);
    disc(0.12, -0.04, -0.12, 0x8a76bc, 1, Math.PI);
    disc(0.1, 0.055, -0.14, 0x554c80, 2, Math.PI);
  } else if (print === 1) {
    box(0.008, 0.28, 0.002, 0x66794f, place(0, -0.03, 0.019));
    for (let i = 0; i < 6; i++)
      disc(
        0.05,
        i % 2 ? 0.052 : -0.052,
        -0.09 + i * 0.042,
        i % 3 ? 0x799a70 : 0x9ab583,
        1,
        Math.PI * 2,
        0.55,
      );
  } else {
    box(0.29, 0.18, 0.002, 0x625c8c, place(0, -0.1, 0.019));
    disc(0.08, 0, 0.06, 0xe29664);
    box(0.29, 0.008, 0.002, 0xece2cf, place(0, -0.08, 0.021));
    box(0.18, 0.006, 0.002, 0xece2cf, place(0.02, -0.12, 0.021));
  }
}

/** Wooden case and paper face; the hands move, so they are drawn apart. */
function clock(builder: Builder): void {
  const at = (dx: number, dy: number, inward: number): [number, number, number] => {
    const [x, z] = onFarWall(CLOCK.u + dx, FIREPLACE.depth + inward);
    return [x, CLOCK.y + dy, z];
  };
  const turn: [number, number, number] = [0, FAR_YAW, 0];
  const r = CLOCK.radius;
  builder.add(new CylinderGeometry(r, r, 0.04, 48).rotateX(Math.PI / 2), {
    color: 0x6e4a35,
    at: at(0, 0, 0.022),
    turn,
  });
  builder.add(new TorusGeometry(r - 0.012, 0.018, 8, 40), {
    color: 0x8a5c3d,
    texture: "wood",
    at: at(0, 0, 0.043),
    turn,
  });
  builder.add(new CircleGeometry(r - 0.022, 48), { color: 0xeadfca, at: at(0, 0, 0.0435), turn });
  for (let i = 0; i < 12; i++) {
    const a = (i / 12) * Math.PI * 2;
    const long = i % 3 === 0;
    builder.add(softBox(0.006, long ? 0.022 : 0.012, 0.002, 0.001, 2), {
      color: 0x3f3444,
      at: at(Math.sin(a) * (r - 0.042), Math.cos(a) * (r - 0.042), 0.045),
      turn: [0, FAR_YAW, -a],
    });
  }
}

function curtain(builder: Builder): void {
  const top = WINDOW.y1 + 0.3;
  for (const [u, width, phase] of [
    [WINDOW.u1 + 0.3, 0.34, 0.4],
    [WINDOW.u0 - 0.27, 0.22, 2.1],
  ] as const) {
    const folds = surface(
      steps(-width / 2, width / 2, 0.02),
      steps(0.04, top, 0.13),
      (a, y, position, normal) => {
        const gather = 1 - 0.42 * Math.exp(-(((y - 1.05) / 0.28) ** 2));
        const w = (a / width) * Math.PI * 7 + phase + Math.sin(y * 3) * 0.35;
        const [px, pz] = onFarWall(
          u + a * gather,
          0.085 + Math.sin(w) * 0.03 * (1.1 - 0.3 * gather),
        );
        position.set(px, y, pz);
        normal.set(-Math.cos(w) * 0.85, 0, 1).normalize();
      },
    );
    builder.add(folds, { color: 0xc6885d, texture: "wool" });
    const [tx, tz] = onFarWall(u, 0.1);
    builder.add(new TorusGeometry(width * 0.31, 0.014, 6, 22), {
      color: 0x7d68a8,
      texture: "wool",
      at: [tx, 1.05, tz],
      turn: [Math.PI / 2, 0, 0],
    });
  }
  const [a, az] = onFarWall(WINDOW.u0 - 0.43, 0.085);
  const [b, bz] = onFarWall(WINDOW.u1 + 0.5, 0.085);
  builder.add(new CylinderGeometry(0.015, 0.015, b - a, 12).rotateZ(Math.PI / 2), {
    color: 0x5a3c2b,
    texture: "wood",
    at: [(a + b) / 2, top + 0.02, (az + bz) / 2],
  });
  for (const [x, z] of [
    [a, az],
    [b, bz],
  ] as const) {
    builder.add(new CylinderGeometry(0.028, 0.028, 0.03, 16).rotateZ(Math.PI / 2), {
      color: 0xc99a55,
      at: [x, top + 0.02, z],
    });
  }
}

export function decor(builder: Builder): void {
  picture(builder, [CORNER.farLeft[0] + 0.09, 1.45, -1.15], Math.PI / 2, 1, 0, -0.035);
  picture(builder, [CORNER.farLeft[0] + 0.09, 1.72, -1.7], Math.PI / 2, 0.62, 2, 0.028);
  picture(builder, [CORNER.farRight[0] - 0.09, 1.45, -1.5], -Math.PI / 2, 1.25, 1, 0.02);
  clock(builder);
  curtain(builder);
  hangingPlant(builder, [-2.0, 1.95, -2.1], CEILING);
  const wire = new CatmullRomCurve3(
    BULBS.map(([u, y]) => {
      const [x, z] = onFarWall(u, 0.05);
      return new Vector3(x, y + 0.018, z);
    }),
  );
  builder.add(new TubeGeometry(wire, 130, 0.003, 3), { color: 0x2f2a24 });
  for (const [u, y] of BULBS) {
    const [x, z] = onFarWall(u, 0.052);
    builder.add(new CylinderGeometry(0.006, 0.006, 0.014, 6), {
      color: 0x2f2a24,
      at: [x, y + 0.012, z],
    });
  }
}
