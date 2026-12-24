// Three or more in one sweep: who is on a run, and the carved "x5" that springs up where they were cut.
import {
  CanvasTexture,
  Mesh,
  MeshBasicMaterial,
  PlaneGeometry,
  SRGBColorSpace,
  Vector3,
} from "three";

/** Seconds between two cuts of one sweep. */
const GAP = 0.24;
const SHOWS = 0.7;
const MOST = 12;
/** Metres behind the cut, above it and out to its side, so that the next fruit stays clear. */
const BEHIND = 0.7;
const ABOVE = 0.45;
const ASIDE = 0.3;

export interface Combo {
  object: Mesh;
  /** A whole fruit taken by this hand at `now`; how many the sweep has so far. */
  cut(hand: number, at: Vector3, now: number): number;
  update(dt: number, eyes: Vector3): void;
  clear(): void;
}

/** Letters carved of wood: a dark body set off below, a honey face, a light upper edge. */
function carved(text: string): CanvasTexture {
  const canvas = document.createElement("canvas");
  canvas.width = 384;
  canvas.height = 224;
  // CPU-backed: an accelerated canvas comes back black after a GPU reset.
  const g = canvas.getContext("2d", { willReadFrequently: true })!;
  g.font = "800 176px Nunito, system-ui, sans-serif";
  g.textAlign = "center";
  g.textBaseline = "middle";
  g.lineJoin = "round";
  g.shadowColor = "rgba(0,0,0,0.55)";
  g.shadowBlur = 18;
  g.shadowOffsetY = 8;
  g.strokeStyle = "#2a1406";
  g.lineWidth = 30;
  g.strokeText(text, 192, 118);
  g.shadowColor = "transparent";
  g.fillStyle = "#6e3a14";
  g.fillText(text, 192, 122);
  const wood = g.createLinearGradient(0, 40, 0, 190);
  wood.addColorStop(0, "#ffe6a8");
  wood.addColorStop(0.45, "#ffb347");
  wood.addColorStop(1, "#d9731f");
  g.fillStyle = wood;
  g.fillText(text, 192, 110);
  g.strokeStyle = "rgba(255,246,214,0.9)";
  g.lineWidth = 3;
  g.strokeText(text, 192, 108);
  const map = new CanvasTexture(canvas);
  map.colorSpace = SRGBColorSpace;
  return map;
}

export function createCombo(): Combo {
  const signs: CanvasTexture[] = [];
  const material = new MeshBasicMaterial({
    transparent: true,
    depthWrite: false,
    toneMapped: false,
  });
  const object = new Mesh(new PlaneGeometry(0.45, 0.2625), material);
  object.visible = false;
  object.renderOrder = 8;
  const runs = [0, 1].map(() => ({ count: 0, last: -9, sum: new Vector3() }));
  let age = SHOWS;
  let fresh = false;
  const away = new Vector3();

  return {
    object,
    cut(hand, at, now) {
      const run = runs[hand]!;
      if (now - run.last > GAP) {
        run.count = 0;
        run.sum.set(0, 0, 0);
      }
      run.last = now;
      run.count++;
      run.sum.add(at);
      if (run.count >= 3) {
        const shown = Math.min(MOST, run.count);
        material.map = signs[shown] ??= carved(`\u00d7${shown}`);
        // The first of these maps turns the shader's texture on.
        if (age >= SHOWS) material.needsUpdate = true;
        object.position.copy(run.sum).divideScalar(run.count);
        object.visible = true;
        fresh = true;
        age = 0;
      }
      return run.count;
    },
    update(dt, eyes) {
      if (!object.visible) return;
      if (fresh) {
        fresh = false;
        away.subVectors(object.position, eyes).setY(0).normalize();
        // To the right of the line of sight, towards the side the cut was on.
        const side = object.position.x < eyes.x ? -1 : 1;
        object.position.x += away.x * BEHIND - away.z * side * ASIDE;
        object.position.z += away.z * BEHIND + away.x * side * ASIDE;
        object.position.y += ABOVE;
      }
      age += dt;
      object.lookAt(eyes);
      object.position.y += dt * 0.07;
      // Springs up past its size and settles.
      const grow = 1 - Math.exp(-age * 14) * Math.cos(age * 24);
      object.scale.setScalar(
        Math.max(0.01, grow) * (1 + 0.04 * Math.min(8, runs[0]!.count + runs[1]!.count)),
      );
      material.opacity = Math.min(1, (SHOWS - age) * 3.5);
      if (age >= SHOWS) object.visible = false;
    },
    clear() {
      for (const run of runs) run.last = -9;
      object.visible = false;
      age = SHOWS;
    },
  };
}
