// Hits, the chain and its multiplier: the only score of a round, dim figures beside the track and a small
// number flying off from each hit.
import {
  AdditiveBlending,
  CanvasTexture,
  Group,
  LinearFilter,
  Mesh,
  MeshBasicMaterial,
  type Object3D,
  PlaneGeometry,
  SRGBColorSpace,
  Vector3,
} from "three";
import { t } from "../text";
import { createNumbers } from "./point-numbers";
import type { Points } from "./types";

export interface Score extends Points {
  object: Object3D;
  readonly score: number;
  readonly accuracy: number;
  /** The longest chain of the round. */
  readonly best: number;
  /** Wooden plates at the two ends of a stage's wall, instead of dim figures beside the track. */
  hang(plates: boolean): void;
  reset(): void;
  update(dt: number): void;
}

/** Degrees to either side, metres out, and the size of a wooden plate against a panel of the track. */
const PLATE = { bearing: (39 * Math.PI) / 180, out: 3.05, up: 1.62, size: 0.42 };

/** A board of honey wood with a dark rim and two nails, over the whole canvas. */
function board(g: CanvasRenderingContext2D): void {
  const wood = g.createLinearGradient(0, 8, 0, 280);
  wood.addColorStop(0, "#8a4a1c");
  wood.addColorStop(1, "#4a220a");
  g.fillStyle = wood;
  g.strokeStyle = "#1f0e04";
  g.lineWidth = 12;
  g.beginPath();
  g.roundRect(8, 8, 368, 272, 30);
  g.fill();
  g.stroke();
  g.fillStyle = "#d8a860";
  for (const x of [38, 346]) {
    g.beginPath();
    g.arc(x, 40, 9, 0, Math.PI * 2);
    g.fill();
  }
}

/** A chain worth a flight up the track. */
const FLIGHTS = [25, 50, 100];
const FLIGHT = 1.6;

function sheet(width: number, height: number, meters: number, glows: boolean) {
  const canvas = document.createElement("canvas");
  canvas.width = width;
  canvas.height = height;
  // CPU-backed: an accelerated canvas comes back black after a GPU reset.
  const g = canvas.getContext("2d", { willReadFrequently: true })!;
  const map = new CanvasTexture(canvas);
  map.colorSpace = SRGBColorSpace;
  map.minFilter = LinearFilter;
  map.generateMipmaps = false;
  const mesh = new Mesh(
    new PlaneGeometry(meters, (meters * height) / width),
    new MeshBasicMaterial({
      map,
      transparent: true,
      depthWrite: false,
      toneMapped: false,
      ...(glows ? { blending: AdditiveBlending } : {}),
    }),
  );
  mesh.renderOrder = 2;
  return { g, map, mesh };
}

export function createPoints(onMilestone: () => void = () => {}): Score {
  const object = new Group();
  const panels = [0, 1].map(() => {
    const panel = sheet(384, 288, 1.36, false);
    object.add(panel.mesh);
    return panel;
  });
  const flying = sheet(384, 192, 1.6, true);
  flying.mesh.visible = false;
  object.add(flying.mesh);
  const numbers = createNumbers();
  object.add(numbers.object);
  const from = new Vector3();

  let score = 0;
  let good = 0;
  let asked = 0;
  let chain = 0;
  let best = 0;
  let multiplier = 1;
  let bump = 0;
  let flight = FLIGHT;
  let golden = false;
  let plates = false;
  let size = 1;

  const write = (which: 0 | 1): void => {
    const { g, map } = panels[which]!;
    g.clearRect(0, 0, 384, 288);
    if (plates) board(g);
    // Cream on wood; dim over the night sky.
    const faint = golden ? "#c8952c" : plates ? "#e2bd86" : "#565a78";
    const bright = golden ? "#ffc634" : plates ? "#fff1d2" : "#a9abc6";
    g.textAlign = "center";
    g.textBaseline = "alphabetic";
    g.fillStyle = faint;
    g.font = "600 40px Nunito, system-ui, sans-serif";
    g.fillText(which === 0 ? t("Score") : t("Chain"), 192, 76, 320);
    g.fillStyle = bright;
    g.font = `800 ${which === 0 ? 104 : 140}px Nunito, system-ui, sans-serif`;
    g.fillText(String(which === 0 ? score : chain), 192, which === 0 ? 184 : 212, 330);
    if (which === 0) {
      g.fillStyle = multiplier > 1 ? bright : faint;
      g.font = "800 58px Nunito, system-ui, sans-serif";
      g.fillText(`\u00d7${multiplier}`, 192, 250);
    }
    map.needsUpdate = true;
  };

  const fly = (value: number): void => {
    const { g, map } = flying;
    g.clearRect(0, 0, 384, 192);
    g.textAlign = "center";
    g.textBaseline = "middle";
    g.font = "800 150px Nunito, system-ui, sans-serif";
    g.shadowColor = "rgba(150,170,255,0.8)";
    g.shadowBlur = 34;
    g.fillStyle = "#c9ccf0";
    g.fillText(String(value), 192, 102);
    g.shadowBlur = 0;
    map.needsUpdate = true;
    flight = 0;
    flying.mesh.visible = true;
  };

  const hang = (on: boolean): void => {
    plates = on;
    size = on ? PLATE.size : 1;
    panels.forEach((panel, which) => {
      const side = which * 2 - 1;
      const x = side * (on ? Math.sin(PLATE.bearing) * PLATE.out : 2.5);
      const z = on ? -Math.cos(PLATE.bearing) * PLATE.out : -6;
      panel.mesh.position.set(x, on ? PLATE.up : 2.02, z);
      panel.mesh.rotation.y = Math.atan2(-x, -z);
      panel.mesh.scale.setScalar(size);
    });
  };
  hang(false);

  return {
    object,
    hang,
    hit(quality, worth, at) {
      chain++;
      best = Math.max(best, chain);
      if (chain === 4 || chain === 12 || chain === 28) multiplier = Math.min(8, multiplier * 2);
      const gain = Math.round(quality * worth * multiplier);
      score += gain;
      numbers.add(gain, from.subVectors(at, object.position));
      good++;
      asked++;
      bump = 1;
      write(0);
      write(1);
      if (!FLIGHTS.includes(chain)) return;
      fly(chain);
      onMilestone();
    },
    miss() {
      asked++;
      chain = 0;
      multiplier = Math.max(1, multiplier / 2);
      write(0);
      write(1);
    },
    gold(on) {
      if (on === golden) return;
      golden = on;
      write(0);
      write(1);
    },
    reset() {
      golden = false;
      score = good = asked = chain = best = bump = 0;
      multiplier = 1;
      flight = FLIGHT;
      flying.mesh.visible = false;
      numbers.clear();
      write(0);
      write(1);
    },
    update(dt) {
      bump *= Math.exp(-dt * 11);
      panels[1]!.mesh.scale.setScalar(size * (1 + bump * 0.09));
      numbers.update(dt);
      if (flight >= FLIGHT) return;
      flight += dt;
      const k = Math.min(1, flight / FLIGHT);
      // Before a wall it stays on this side of it.
      flying.mesh.position.set(0, 2.3 + k * (plates ? 0.6 : 2.6), plates ? -2.8 : -7 - k * k * 30);
      flying.mesh.scale.setScalar(plates ? 0.35 + k * 0.4 : 0.7 + k * 2.4);
      flying.mesh.material.opacity = Math.min(1, k * 8) * (1 - k);
      if (k === 1) flying.mesh.visible = false;
    },
    get chain() {
      return chain;
    },
    get score() {
      return score;
    },
    get accuracy() {
      return asked ? good / asked : 0;
    },
    get best() {
      return best;
    },
  };
}
