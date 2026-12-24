/** The few real things just outside the glass: snow on the sill, a roof below, a fir bough and a lantern. */
import {
  BoxGeometry,
  BufferGeometry,
  Color,
  ConeGeometry,
  CylinderGeometry,
  Float32BufferAttribute,
  IcosahedronGeometry,
  Mesh,
  MeshBasicMaterial,
  Quaternion,
  Vector3,
} from "three";
import { mergeGeometries } from "three/examples/jsm/utils/BufferGeometryUtils.js";
import { seeded, steps, surface } from "../geometry";
import { FAR_YAW, onFarWall, WINDOW } from "../layout";

const KEY = new Vector3(-0.55, 0.52, 0.64).normalize();
export const LANTERN = new Vector3(2.34, 1.1, -4.5);
const SNOW = 0xdfe6f7;

/** Moonlight, the blue of the sky and the lantern's warmth, put into the corners; snow gets soft drift shades. */
function lit(geometry: BufferGeometry, color: number, own = 0): BufferGeometry {
  const flat = geometry.index ? geometry.toNonIndexed() : geometry;
  if (!flat.getAttribute("normal")) flat.computeVertexNormals();
  const position = flat.getAttribute("position");
  const normal = flat.getAttribute("normal");
  const colors = new Float32Array(position.count * 3);
  const albedo = new Color(color);
  const p = new Vector3();
  const n = new Vector3();
  const to = new Vector3();
  for (let i = 0; i < position.count; i++) {
    p.fromBufferAttribute(position, i);
    n.fromBufferAttribute(normal, i);
    const moon = Math.max(0, (n.dot(KEY) + 0.2) / 1.2);
    to.subVectors(LANTERN, p);
    const away = to.lengthSq();
    const warm = own ? 0 : (0.3 * Math.max(0, n.dot(to.normalize()) * 0.8 + 0.2)) / (away + 0.25);
    const sky = 0.6 + 0.4 * n.y;
    const cold = color === SNOW ? [0.74, 0.72, 0.66] : [1, 1, 1];
    const drift =
      color === SNOW
        ? 1 + Math.sin(p.x * 7 + p.z * 11) * Math.sin(p.x * 17 - p.z * 5 + p.y * 13) * 0.09
        : 1;
    colors[i * 3] = own || albedo.r * ((0.21 * moon + 0.05 * sky) * cold[0]! + warm) * drift;
    colors[i * 3 + 1] = own
      ? own * 0.55
      : albedo.g * ((0.31 * moon + 0.075 * sky) * cold[1]! + warm * 0.5) * drift;
    colors[i * 3 + 2] = own
      ? own * 0.2
      : albedo.b * ((0.66 * moon + 0.22 * sky) * cold[2]! + warm * 0.2) * drift;
  }
  flat.setAttribute("color", new Float32BufferAttribute(colors, 3));
  flat.deleteAttribute("uv");
  return flat;
}

function bar(
  from: Vector3,
  to: Vector3,
  radius: number,
  tip: number,
  color: number,
): BufferGeometry {
  const along = to.clone().sub(from);
  const geometry = new CylinderGeometry(tip, radius, along.length(), 7, 1, true);
  geometry.applyQuaternion(
    new Quaternion().setFromUnitVectors(new Vector3(0, 1, 0), along.normalize()),
  );
  return lit(
    geometry.translate((from.x + to.x) / 2, (from.y + to.y) / 2, (from.z + to.z) / 2),
    color,
  );
}

function pillow(
  x: number,
  y: number,
  z: number,
  rx: number,
  ry: number,
  rz: number,
  tilt = 0,
): BufferGeometry {
  const geometry = new IcosahedronGeometry(1, 1).scale(rx, ry, rz);
  const position = geometry.getAttribute("position");
  const normal = geometry.getAttribute("normal");
  const n = new Vector3();
  for (let i = 0; i < position.count; i++) {
    n.fromBufferAttribute(position, i);
    n.set(n.x / (rx * rx), n.y / (ry * ry), n.z / (rz * rz)).normalize();
    normal.setXYZ(i, n.x, n.y, n.z);
  }
  geometry.rotateZ(tilt);
  return lit(geometry.translate(x, y, z), SNOW);
}

function sill(): BufferGeometry {
  const width = WINDOW.u1 - WINDOW.u0;
  const geometry = surface(
    steps(0, width, 0.05),
    steps(0, 1, 0.2).reverse(),
    (u, k, position, normal) => {
      const lump = 0.062 + Math.sin(u * 9) * 0.016 + Math.sin(u * 23 + 1) * 0.006;
      const [x, z] = onFarWall(WINDOW.u0 + u, -0.115 - (1 - k) * 0.12);
      position.set(x, WINDOW.y0 + Math.sin(Math.min(1, k * 1.25) * Math.PI * 0.62) * lump, z);
      const along = -(Math.cos(u * 9) * 0.55 + Math.cos(u * 23 + 1) * 0.7);
      normal
        .set(along, Math.sin(k * 2.2 + 0.4), Math.cos(k * 2.2 + 0.4))
        .normalize()
        .applyAxisAngle(new Vector3(0, 1, 0), FAR_YAW);
    },
  );
  geometry.computeVertexNormals();
  return lit(geometry, SNOW);
}

/** The woodshed roof under the window: deep snow with a soft lip, boards and icicles. */
function roof(parts: BufferGeometry[]): void {
  const random = seeded(17);
  const [left, width, ridge, back, run, drop] = [-1.15, 2.3, -0.16, -5.5, 1.25, 0.6];
  const round = (from: number): number =>
    Math.sqrt(Math.max(0, 1 - (1 - Math.min(1, from / 0.3)) ** 2));
  const slope = surface(
    steps(0, width, 0.09),
    steps(0, 1, 0.08).reverse(),
    (u, w, position, normal) => {
      const deep =
        0.2 *
        round(Math.min(u, width - u)) *
        (0.35 + 0.65 * round((1 - w) * run)) *
        (1 + 0.18 * Math.sin(u * 7 + w * 4) * Math.sin(u * 3.1));
      position.set(left + u, ridge - drop * w + deep, back + run * w);
      normal
        .set(
          (u < 0.3 ? u - 0.3 : u > width - 0.3 ? u - width + 0.3 : 0) * 2,
          1,
          0.45 + Math.max(0, w - 0.8) * 4,
        )
        .normalize();
    },
  );
  slope.computeVertexNormals();
  parts.push(lit(slope, SNOW));
  // The roof board is a little wider than its snow, so a wooden rim runs down both sides.
  parts.push(
    lit(
      new BoxGeometry(width + 0.1, 0.08, 1.28)
        .rotateX(Math.atan2(drop, run))
        .translate(left + width / 2, ridge - drop * 0.54 - 0.045, back + run * 0.54),
      0x5a3724,
    ),
  );
  for (let x = 0.08; x < width; x += 0.17)
    parts.push(
      lit(
        new BoxGeometry(0.155, 0.9, 0.05).translate(
          left + x,
          ridge - drop - 0.45,
          back + run - 0.12,
        ),
        x % 0.34 > 0.17 ? 0x5a3724 : 0x442818,
      ),
    );
  for (let x = 0.06; x < width - 0.04; x += 0.05 + random() * 0.13) {
    const length = 0.04 + random() ** 3 * 0.24;
    parts.push(
      lit(
        new ConeGeometry(0.012 + random() * 0.009, length, 5)
          .rotateX(Math.PI)
          .translate(left + x, ridge - drop - 0.03 - length / 2, back + run + 0.02),
        0xcfe2ff,
      ),
    );
  }
}

/** A fir bough reaching in from the upper left, loaded with snow. */
function bough(): BufferGeometry {
  const parts: BufferGeometry[] = [];
  const random = seeded(29);
  const stem = [
    new Vector3(-0.8, 2.66, -4.1),
    new Vector3(-0.38, 2.45, -4.02),
    new Vector3(-0.02, 2.29, -3.98),
    new Vector3(0.27, 2.21, -3.96),
  ];
  const needles = (from: Vector3, to: Vector3): void => {
    const position: number[] = [];
    const along = to.clone().sub(from).normalize();
    for (let i = 0; i < 90; i++) {
      const root = from.clone().lerp(to, i / 90);
      const side = i % 2 ? 1 : -1;
      const long = 0.03 + random() * 0.028;
      const tip = root
        .clone()
        .addScaledVector(along, long * 0.7)
        .add(new Vector3(0, side * long * 0.55 - long * 0.45, (random() - 0.5) * 0.05));
      position.push(
        root.x,
        root.y,
        root.z,
        tip.x,
        tip.y,
        tip.z,
        root.x + along.x * 0.016,
        root.y + along.y * 0.016,
        root.z,
      );
    }
    const geometry = new BufferGeometry();
    geometry.setAttribute("position", new Float32BufferAttribute(position, 3));
    parts.push(lit(geometry, random() > 0.5 ? 0x2e5a4c : 0x21453c));
  };
  /** Snow as it lies on a twig: a few uneven clumps, never a plate. */
  const heap = (from: Vector3, to: Vector3, count: number, size: number): void => {
    const tilt = Math.atan2(to.y - from.y, to.x - from.x);
    const long = from.distanceTo(to) / count;
    for (let i = 0; i < count; i++) {
      const p = from.clone().lerp(to, (i + 0.3 + random() * 0.4) / count);
      const s = size * (0.6 + random() * 0.7);
      parts.push(
        pillow(p.x, p.y + s * 0.25, p.z + 0.02, long * (0.6 + random() * 0.3), s * 0.55, s, tilt),
      );
    }
  };
  for (let i = 0; i < 3; i++) {
    const [a, b] = [stem[i]!, stem[i + 1]!];
    parts.push(bar(a, b, 0.022 - i * 0.005, 0.017 - i * 0.005, 0x4a3022));
    needles(a, b);
    heap(a, b, 6, 0.027 - i * 0.003);
    for (let k = 0; k < 4; k++) {
      const from = a.clone().lerp(b, (k + 0.3) / 4);
      const to = from
        .clone()
        .add(new Vector3(0.08 + random() * 0.14, -0.05 - random() * 0.15, (k % 2 ? 1 : -1) * 0.09));
      parts.push(bar(from, to, 0.007, 0.002, 0x4a3022));
      needles(from, to);
      heap(from, to, 3, 0.02);
    }
  }
  return mergeGeometries(parts)!;
}

function lantern(parts: BufferGeometry[]): void {
  const { x, y, z } = LANTERN;
  const iron = 0x2a2026;
  parts.push(bar(new Vector3(x, y - 1.6, z), new Vector3(x, y - 0.11, z), 0.035, 0.028, 0x54382a));
  parts.push(lit(new BoxGeometry(0.13, 0.19, 0.13).translate(x, y, z), 0xffffff, 1.3));
  for (const sx of [-1, 1])
    for (const sz of [-1, 1])
      parts.push(
        lit(new BoxGeometry(0.018, 0.21, 0.018).translate(x + sx * 0.068, y, z + sz * 0.068), iron),
      );
  parts.push(
    lit(new ConeGeometry(0.135, 0.08, 4).rotateY(Math.PI / 4).translate(x, y + 0.14, z), iron),
  );
  parts.push(lit(new BoxGeometry(0.16, 0.025, 0.16).translate(x, y - 0.11, z), iron));
  parts.push(pillow(x, y + 0.18, z, 0.07, 0.035, 0.07));
}

export function nearThings(): { still: Mesh; sway(time: number, gust: number): void; bough: Mesh } {
  const material = new MeshBasicMaterial({ vertexColors: true, side: 2, toneMapped: false });
  const parts = [sill()];
  roof(parts);
  lantern(parts);
  const still = new Mesh(mergeGeometries(parts)!, material);
  // The bough turns about where it leaves the tree.
  const root = new Vector3(-0.8, 2.66, -4.1);
  const branch = new Mesh(bough().translate(-root.x, -root.y, -root.z), material);
  branch.position.copy(root);
  return {
    still,
    bough: branch,
    sway(time, gust) {
      branch.rotation.z = Math.sin(time * 0.9) * 0.006 * (1 + gust * 5) - gust * 0.035;
    },
  };
}
