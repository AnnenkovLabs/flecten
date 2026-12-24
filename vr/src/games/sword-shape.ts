// The sword's shape: a turned wooden grip with a wool wrap, a glowing ring, and a round blade of light.
import {
  BufferAttribute,
  type BufferGeometry,
  type Color,
  Curve,
  LatheGeometry,
  TorusGeometry,
  TubeGeometry,
  Vector2,
  Vector3,
} from "three";
import { WOOL } from "./material";
import { join, part } from "./shapes";

/** The blade at its unit length; a round scales it, the cube round to 1 m. */
export const BLADE_LENGTH = 0.76;
/** Radius along the blade: a round body of 34 mm with a tapered, rounded tip. */
const PROFILE: ReadonlyArray<readonly [number, number]> = [
  [0, 0.017],
  [0.9, 0.0165],
  [0.95, 0.0135],
  [0.985, 0.008],
  [1, 0],
];

/** Running along -z. */
function edge(): BufferGeometry {
  const geometry = new LatheGeometry(
    PROFILE.map(([k, radius]) => new Vector2(radius, k * BLADE_LENGTH)),
    14,
  ).rotateX(-Math.PI / 2);
  return part(geometry, WOOL.cream);
}

/** The ring the light comes out of, where the blade starts. */
const emitter = (): BufferGeometry =>
  part(new TorusGeometry(0.0195, 0.0042, 8, 24).translate(0, 0, -0.08), WOOL.cream);

/** Grip, blade and ring in one, so a hand is one draw; `blade` tells them apart: 0, 1, 2. */
export function swordGeometry(accent: Color): BufferGeometry {
  // Slimmer than it was carved.
  const parts = [handle(accent).scale(0.86, 0.86, 1), edge(), emitter()];
  const all = join(parts);
  const blade = new Float32Array(all.getAttribute("position").count);
  let at = 0;
  for (const [i, piece] of parts.entries()) {
    const count = piece.getAttribute("position").count;
    blade.fill(i, at, at + count);
    at += count;
  }
  all.setAttribute("blade", new BufferAttribute(blade, 1));
  return all;
}

/** A cord wound round the grip from `from` to `to`. */
class Wound extends Curve<Vector3> {
  constructor(
    private from: number,
    private to: number,
    private turns: number,
    private phase: number,
  ) {
    super();
  }
  override getPoint(t: number, out = new Vector3()): Vector3 {
    const a = t * this.turns * Math.PI * 2 + this.phase;
    return out.set(
      Math.cos(a) * 0.0183,
      Math.sin(a) * 0.0183,
      this.from + (this.to - this.from) * t,
    );
  }
}

/** Wood takes no knit: every point reads the same pale spot of the grain texture. */
function grain(geometry: BufferGeometry): BufferGeometry {
  const position = geometry.getAttribute("position");
  const uv = geometry.getAttribute("uv");
  for (let i = 0; i < position.count; i++)
    uv.setXY(
      i,
      Math.atan2(position.getY(i), position.getX(i)) / 6.283 + 0.5,
      position.getZ(i) * 2.2 + 0.5,
    );
  return geometry;
}

/** Carved wooden grip centred on the palm, running along -z towards the blade, wrapped in dyed wool. */
function handle(accent: Color): BufferGeometry {
  const wood = (profile: Array<[number, number]>, shade = 1): BufferGeometry =>
    part(
      new LatheGeometry(
        profile.map(([x, y]) => new Vector2(x, y)),
        18,
      ).rotateX(-Math.PI / 2),
      WOOL.oak,
      shade,
    );
  // Two plies side by side, one a shade darker, so it reads as wound yarn.
  const ply = (phase: number, shade: number): BufferGeometry =>
    part(new TubeGeometry(new Wound(-0.062, 0.042, 9, phase), 140, 0.0031, 5), accent, shade);
  return grain(
    join([
      wood([
        [0, -0.1],
        [0.016, -0.096],
        [0.023, -0.085],
        [0.015, -0.07],
        [0.017, -0.045],
        [0.0185, -0.02],
        [0.0165, 0.005],
        [0.018, 0.025],
        [0.0145, 0.05],
        [0.017, 0.058],
      ]),
      wood(
        [
          [0.017, 0.056],
          [0.031, 0.062],
          [0.029, 0.074],
          [0.012, 0.08],
          [0, 0.08],
        ],
        0.7,
      ),
      ply(0, 1),
      ply(Math.PI, 0.66),
      part(new TorusGeometry(0.019, 0.0034, 6, 20).translate(0, 0, -0.047), WOOL.oak, 0.7),
      part(new TorusGeometry(0.019, 0.0034, 6, 20).translate(0, 0, 0.066), accent, 0.8),
    ]),
  );
}
