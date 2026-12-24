import { Group, Vector2, Vector3, Vector4 } from "three";
import { onFarWall, WINDOW } from "../layout";
import { type LayerUniforms, layerMesh, picture } from "./layers";
import { createLife, type Life } from "./life";
import { LANTERN, nearThings } from "./near";
import type { Manifest } from "./projection";
import { sky } from "./sky";
import { gustAt, slide, snow } from "./weather";

export interface Outside {
  group: Group;
  /** The gust blowing right now, 0 to 1. */
  wind: number;
  /** Resolves when the painted village is in place. */
  ready: Promise<void>;
  celebrate(): void;
  update(time: number, dt: number): void;
}

/** The village beyond the window: painted layers at their depths, the living things between them. */
export function createOutside(): Outside {
  const uniforms: LayerUniforms = {
    time: { value: 0 },
    late: { value: 0 },
    hands: { value: new Vector2() },
    flare: { value: new Vector4() },
  };
  const group = new Group();
  const drift = { value: 0 };
  const gust = { value: 0 };
  const near = nearThings();
  const heavens = sky(uniforms.time);
  const sill = (k: number): [number, number, number] => {
    const [x, z] = onFarWall(WINDOW.u0 + (WINDOW.u1 - WINDOW.u0) * k, -0.17);
    return [x, WINDOW.y0 + 0.012, z];
  };
  // Drawn after the room, nearest first, so whatever is hidden costs nothing.
  near.still.renderOrder = near.bough.renderOrder = 10;
  heavens.renderOrder = 20;
  group.add(
    near.still,
    near.bough,
    heavens,
    snow(uniforms.time, drift, gust),
    slide(sill, uniforms.time),
  );

  let life: Life | undefined;
  const load = async (): Promise<void> => {
    const base = `${import.meta.env.BASE_URL}town/`;
    const response = await fetch(`${base}village.json`);
    if (!response.ok)
      throw new Error(`village.json: ${response.status}, run \`bun vr/scripts/town.ts\``);
    const manifest = (await response.json()) as Manifest;
    const [lights, atlas, ...maps] = await Promise.all([
      picture(`${base}lights.webp`, false),
      picture(`${base}figures.webp`),
      ...manifest.layers.map((_, i) => picture(`${base}layer${i}.webp`)),
    ]);
    manifest.layers.forEach((layer, i) => {
      const mesh = layerMesh(layer, manifest.mask, maps[i]!, lights!, uniforms);
      mesh.renderOrder = 11 + i;
      group.add(mesh);
    });
    life = createLife(manifest, atlas!, [new Vector3().copy(LANTERN)]);
    group.add(life.mesh);
  };

  let cheer = 0;
  let pending = false;
  // Minutes east of Greenwich, read once so the hands need no new dates.
  const zone = -new Date().getTimezoneOffset() * 60;
  return {
    group,
    wind: 0,
    ready: load(),
    celebrate() {
      cheer = 45;
      pending = true;
    },
    update(now, dt) {
      uniforms.time.value = now;
      this.wind = gust.value = gustAt(now);
      drift.value += dt * (0.04 + gust.value * 0.7);
      near.sway(now, gust.value);
      if (pending) life?.launch(now);
      pending = false;
      life?.update(now, gust.value, uniforms.flare.value);
      cheer = Math.max(0, cheer - dt);
      // The sleeping windows wake one breath after the news and dim again long after.
      const wanted = cheer > 0 ? Math.min(1, cheer / 6) : 0;
      uniforms.late.value += (wanted - uniforms.late.value) * Math.min(1, dt * 1.6);
      const seconds = Date.now() / 1000 + zone;
      uniforms.hands.value.set(
        ((seconds / 3600) % 1) * Math.PI * 2,
        ((seconds / 43200) % 1) * Math.PI * 2,
      );
    },
  };
}
