// The shapes: one turned body per fruit from the same curve the shader reads, plus leaves, stems and crowns.
import { BufferAttribute, BufferGeometry, Color, CylinderGeometry, Vector3 } from "three";
import { mergeGeometries } from "three/examples/jsm/utils/BufferGeometryUtils.js";
import { type Kind, SKIN } from "./kinds";

/** Radius of the body at height `h`, -1 to 1, without bumps. The shader has the same curve. */
export const radiusAt = (kind: Kind, h: number): number =>
  kind.r * Math.max(0, 1 - h * h) ** (kind.blunt / 2) * (1 + kind.taper * h);

/** A point of the surface: `psi` 0 at the bottom to PI at the top, `theta` round the axis. */
function surface(kind: Kind, psi: number, theta: number, out: Vector3): Vector3 {
  const h = -Math.cos(psi);
  const share = Math.sin(psi) ** kind.blunt;
  let r = kind.r * share * (1 + kind.taper * h);
  const y = kind.h * h - kind.dent * kind.h * h * Math.exp(-((share / 0.36) ** 2)) * 1.6;
  if (kind.skin === SKIN.pineapple) {
    // The eyes of a pineapple stand out in a lattice.
    const u = (theta / (Math.PI * 2)) * 9;
    const v = h * 4.2;
    const cell = Math.max(Math.abs(((u + v + 90) % 1) - 0.5), Math.abs(((u - v + 90) % 1) - 0.5));
    r *= 1 + 0.085 * (0.5 - cell) * share;
  } else if (kind.skin === SKIN.peach) {
    r *= 1 - 0.07 * Math.exp(-((Math.sin((theta - 1.2) / 2) / 0.14) ** 2));
  } else if (kind.skin === SKIN.apple) {
    r *= 1 + 0.025 * Math.cos(theta * 5) * Math.max(0, -h);
  }
  return out.set(r * Math.cos(theta) + kind.bend * (h * h - 0.35), y, r * Math.sin(theta));
}

function body(kind: Kind, around: number, up: number): BufferGeometry {
  const position: number[] = [];
  const index: number[] = [];
  const at = new Vector3();
  for (let j = 0; j <= up; j++)
    for (let i = 0; i < around; i++) {
      surface(kind, (j / up) * Math.PI, (i / around) * Math.PI * 2, at);
      position.push(at.x, at.y, at.z);
    }
  for (let j = 0; j < up; j++)
    for (let i = 0; i < around; i++) {
      const a = j * around + i;
      const b = j * around + ((i + 1) % around);
      index.push(a, a + around, b, b, a + around, b + around);
    }
  const geometry = new BufferGeometry();
  geometry.setAttribute("position", new BufferAttribute(new Float32Array(position), 3));
  geometry.setIndex(index);
  geometry.computeVertexNormals();
  const flat = geometry.toNonIndexed();
  const count = flat.getAttribute("position").count;
  flat.setAttribute("color", new BufferAttribute(new Float32Array(count * 3), 3));
  flat.setAttribute("part", new BufferAttribute(new Float32Array(count), 1));
  return flat;
}

/** Dresses a loose piece: its own colour, never cut open. */
function part(source: BufferGeometry, colour: number, tipColour = colour): BufferGeometry {
  const geometry = source.index ? source.toNonIndexed() : source;
  geometry.deleteAttribute("uv");
  const position = geometry.getAttribute("position");
  const along = geometry.getAttribute("along");
  const base = new Color(colour);
  const tip = new Color(tipColour);
  const tone = new Color();
  const colours = new Float32Array(position.count * 3);
  for (let i = 0; i < position.count; i++) {
    tone.copy(base).lerp(tip, along ? along.getX(i) : 0);
    colours.set([tone.r, tone.g, tone.b], i * 3);
  }
  geometry.deleteAttribute("along");
  geometry.setAttribute("color", new BufferAttribute(colours, 3));
  geometry.setAttribute("part", new BufferAttribute(new Float32Array(position.count).fill(1), 1));
  return geometry;
}

/** A pointed blade from `base` along `way`, curling towards `droop`, folded along its rib. */
function leaf(
  base: Vector3,
  way: Vector3,
  droop: Vector3,
  length: number,
  width: number,
  colour: number,
  tipColour = colour,
): BufferGeometry {
  const steps = 4;
  const side = new Vector3().crossVectors(way, droop).normalize();
  if (side.lengthSq() < 0.5) side.set(1, 0, 0).cross(way).normalize();
  const rib = new Vector3().crossVectors(side, way).normalize();
  const position: number[] = [];
  const along: number[] = [];
  const index: number[] = [];
  const at = new Vector3();
  for (let j = 0; j <= steps; j++) {
    const k = j / steps;
    const wide = (width / 2) * Math.sin(Math.PI * (0.18 + 0.82 * k));
    for (let i = -1; i <= 1; i++) {
      at.copy(base)
        .addScaledVector(way, k * length)
        .addScaledVector(droop, k * k * length * 0.5)
        .addScaledVector(side, i * wide)
        .addScaledVector(rib, -Math.abs(i) * wide * 0.5);
      position.push(at.x, at.y, at.z);
      along.push(k);
    }
    if (j === steps) continue;
    for (let i = 0; i < 2; i++) {
      const a = j * 3 + i;
      index.push(a, a + 1, a + 3, a + 1, a + 4, a + 3);
    }
  }
  const geometry = new BufferGeometry();
  geometry.setAttribute("position", new BufferAttribute(new Float32Array(position), 3));
  geometry.setAttribute("along", new BufferAttribute(new Float32Array(along), 1));
  geometry.setIndex(index);
  geometry.computeVertexNormals();
  return part(geometry, colour, tipColour);
}

const stem = (
  kind: Kind,
  y: number,
  length: number,
  radius: number,
  lean: number,
): BufferGeometry =>
  part(
    new CylinderGeometry(radius * 0.8, radius, length, 6, 2)
      .translate(0, length / 2, 0)
      .rotateZ(lean)
      .translate(kind.bend * 0.65, y, 0),
    0x6b4a22,
    0x6b4a22,
  );

/** A ring of leaves at height `y`, `lift` radians up from flat. */
function ring(
  count: number,
  y: number,
  from: number,
  lift: number,
  length: number,
  width: number,
  droop: number,
  colour: number,
  tipColour: number,
  turn = 0,
): BufferGeometry[] {
  return Array.from({ length: count }, (_, i) => {
    const a = (i / count) * Math.PI * 2 + turn;
    const out = new Vector3(Math.cos(a), 0, Math.sin(a));
    const way = out.clone().multiplyScalar(Math.cos(lift)).setY(Math.sin(lift)).normalize();
    return leaf(
      out.multiplyScalar(from).setY(y),
      way,
      new Vector3(0, droop, 0),
      length * (0.85 + ((i * 7) % 5) * 0.075),
      width,
      colour,
      tipColour,
    );
  });
}

function extras(kind: Kind): BufferGeometry[] {
  const { r, h, skin } = kind;
  const top = h * (1 - kind.dent * 1.6);
  if (skin === SKIN.melon) return [stem(kind, h - 0.004, 0.03, 0.007, 0.9)];
  if (skin === SKIN.pineapple)
    return [
      ...ring(9, h * 0.93, r * 0.3, 0.55, h * 0.75, r * 0.36, -0.5, 0x2f6b20, 0x9ab83a),
      ...ring(8, h * 0.96, r * 0.2, 1.0, h * 0.95, r * 0.34, -0.3, 0x3d7d24, 0xb4c848, 0.4),
      ...ring(5, h * 0.98, r * 0.08, 1.4, h * 1.05, r * 0.28, 0.1, 0x4a8a2a, 0xc8d85a, 0.9),
    ];
  if (skin === SKIN.apple)
    return [
      stem(kind, top - 0.006, 0.03, 0.0028, -0.25),
      leaf(
        new Vector3(0.003, top + 0.008, 0),
        new Vector3(0.9, 0.42, 0.2).normalize(),
        new Vector3(0, -0.6, 0),
        0.045,
        0.022,
        0x2f7a1c,
        0x6fae2c,
      ),
    ];
  if (skin === SKIN.citrus) return [stem(kind, h - 0.003, 0.006, 0.006, 0.1)];
  if (skin === SKIN.peach)
    return [
      stem(kind, top - 0.004, 0.012, 0.003, 0.3),
      leaf(
        new Vector3(0, top + 0.004, 0),
        new Vector3(-0.85, 0.3, 0.4).normalize(),
        new Vector3(0, -0.7, 0),
        0.055,
        0.02,
        0x35701c,
        0x7aa82c,
      ),
    ];
  if (skin === SKIN.strawberry)
    return [
      ...ring(7, h * 0.95, r * 0.12, 0.2, r * 0.95, r * 0.4, -0.55, 0x2c7a1e, 0x76b82e),
      stem(kind, h - 0.002, 0.016, 0.0024, 0.2),
    ];
  if (skin === SKIN.dragon)
    return [-0.6, -0.15, 0.3, 0.68].flatMap((height, row) =>
      ring(
        5,
        h * height,
        radiusAt(kind, height) * 0.96,
        0.95,
        h * 0.48,
        r * 0.55,
        -0.35,
        0xd8147a,
        0x8ed03a,
        row * 0.66,
      ),
    );
  if (skin === SKIN.pomegranate)
    return ring(7, h * 0.9, r * 0.16, 1.15, r * 0.42, r * 0.2, 0.55, 0x9a1020, 0xd8843c);
  if (skin === SKIN.banana) return [stem(kind, h * 0.95, 0.024, 0.0075, 0.55)];
  return [];
}

export function fruitGeometry(kind: Kind): BufferGeometry {
  const big = kind.big === 2;
  const lattice = kind.skin === SKIN.pineapple;
  const geometry = body(kind, lattice ? 40 : big ? 36 : 30, lattice ? 28 : big ? 22 : 18);
  const parts = extras(kind);
  return parts.length ? mergeGeometries([geometry, ...parts])! : geometry;
}
