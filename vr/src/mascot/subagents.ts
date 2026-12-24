import {
  type BufferGeometry,
  Color,
  Float32BufferAttribute,
  type Group,
  type Material,
  Mesh,
  MeshBasicMaterial,
} from "three";
import { mergeGeometries } from "three/examples/jsm/utils/BufferGeometryUtils.js";
import { createBlobs } from "../room/effects";
import { softBox } from "../room/geometry";
import { FIREPLACE, onHearth, SHELF, TABLE } from "../room/layout";
import { createAttention } from "./attention";
import { CHARACTERS, type MascotShape } from "./characters";
import type { PlushLight } from "./material";
import { createPlush, geometryOf, type Plush } from "./plush";
import type { ArmPose, BodyBend } from "./rig";

const HEIGHT = 0.14;
/** No pile: at this size and distance it cannot be seen, and it would triple their triangles. */
const DETAIL = { cell: 0.16, shells: 0 };

/** Table spots first, since they are the easiest to see, then the mantel. Offsets are from the parent. */
const SPOTS: ReadonlyArray<{
  on: "table" | "mantel";
  at: readonly [number, number, number];
  yaw: number;
}> = (() => {
  const mantel = (dx: number): [number, number, number] =>
    onHearth(dx, FIREPLACE.mantel, FIREPLACE.depth + 0.1);
  return [
    { on: "table", at: [-0.48, TABLE.y, -0.82], yaw: 0.4 },
    { on: "mantel", at: mantel(-0.3), yaw: 0.3 },
    { on: "mantel", at: [SHELF.x + 0.18, SHELF.top, SHELF.z - 0.45], yaw: 1.15 },
    { on: "mantel", at: mantel(0.06), yaw: 0.2 },
    { on: "mantel", at: mantel(0.42), yaw: 0.05 },
    { on: "table", at: [0.23, TABLE.y, -1.075], yaw: -0.1 },
  ];
})();

type Activity = "typing" | "reading" | "hammering" | "writing" | "waving" | "pondering";
const ACTIVITIES: Activity[] = ["typing", "reading", "hammering", "writing", "pondering", "waving"];

function prop(
  boxes: ReadonlyArray<readonly [number, number, number, number, number, number, number, number]>,
): BufferGeometry {
  const color = new Color();
  return mergeGeometries(
    boxes.map(([w, h, d, x, y, z, tilt, hex]) => {
      const geometry = mergeGeometries(softBox(w, h, d, 0.003, 1))!
        .rotateX(tilt)
        .translate(x, y, z);
      color.setHex(hex);
      const data = new Float32Array(geometry.getAttribute("position").count * 3);
      for (let i = 0; i < data.length; i += 3) data.set([color.r, color.g, color.b], i);
      geometry.setAttribute("color", new Float32BufferAttribute(data, 3));
      return geometry;
    }),
  )!;
}

/** A thumb-sized laptop, book, block or note. */
const PROPS: Partial<Record<Activity, BufferGeometry>> = {
  typing: prop([
    [0.064, 0.0035, 0.042, 0, 0.0018, 0.072, 0, 0x8a5c3d],
    [0.058, 0.002, 0.036, 0, 0.0042, 0.072, 0, 0x5d3f70],
    [0.064, 0.041, 0.003, 0, 0.0235, 0.096, 0.25, 0x8a5c3d],
    [0.056, 0.033, 0.0016, 0, 0.0235, 0.0977, 0.25, 0x5d3f70],
  ]),
  reading: prop([
    [0.034, 0.046, 0.005, -0.018, 0.05, 0.078, -0.5, 0xc97b5a],
    [0.034, 0.046, 0.005, 0.018, 0.05, 0.078, -0.5, 0xc97b5a],
    [0.064, 0.042, 0.003, 0, 0.052, 0.073, -0.5, 0xf0e6d2],
  ]),
  hammering: prop([[0.034, 0.028, 0.034, 0.03, 0.014, 0.08, 0, 0xb5815a]]),
  writing: prop([
    [0.062, 0.003, 0.048, 0, 0.0015, 0.078, 0, 0xf0e6d2],
    [0.04, 0.001, 0.004, -0.004, 0.0035, 0.072, 0, 0x776a86],
    [0.03, 0.001, 0.004, -0.009, 0.0035, 0.085, 0, 0x776a86],
  ]),
};

interface Sub {
  id: string;
  spot: number;
  plush: Plush;
  activity: Activity;
  attention: ReturnType<typeof createAttention>;
  item: Mesh | undefined;
  shadow: Mesh;
  age: number;
  /** Seconds since it started leaving, or -1. */
  leaving: number;
  phase: number;
}

const propMaterial = new MeshBasicMaterial({ vertexColors: true, color: 0xb8a8a0 });

export function createSubagents(
  parents: { table: Group; mantel: Group },
  light: PlushLight,
  mate: MascotShape,
) {
  const shapes = (Object.keys(CHARACTERS) as MascotShape[]).filter((shape) => shape !== mate);
  // Built once, before the room is shown, so none of them costs a hitch later.
  for (const shape of shapes) geometryOf(shape, DETAIL.cell);
  let subs: Sub[] = [];
  let made = 0;
  const arms: [ArmPose, ArmPose] = [
    { lift: 0, reach: 0, bend: 0, curl: 0, stretch: 1 },
    { lift: 0, reach: 0, bend: 0, curl: 0, stretch: 1 },
  ];
  const bend: BodyBend = { twist: 0, pitch: 0, roll: 0, perk: 0 };
  const silent = (): void => {};

  const add = (id: string): void => {
    const taken = new Set(subs.map((sub) => sub.spot));
    const spot = SPOTS.findIndex((_, i) => !taken.has(i));
    if (spot < 0) return;
    const n = made++;
    const plush = createPlush(shapes[n % shapes.length]!, HEIGHT, light, DETAIL);
    const activity = ACTIVITIES[n % ACTIVITIES.length]!;
    const geometry = PROPS[activity];
    const item = geometry && new Mesh(geometry, propMaterial);
    const parent = parents[SPOTS[spot]!.on];
    parent.add(plush.pivot);
    if (item) parent.add(item);
    const {
      at: [x, y, z],
      yaw,
    } = SPOTS[spot]!;
    // Stretched forward, under whatever it holds in front of itself.
    const shadow = createBlobs([
      [x + Math.sin(yaw) * 0.035, y + 0.0012, z + Math.cos(yaw) * 0.035, 0.085, 0.105, 0.6],
    ]);
    parent.add(shadow);
    subs.push({
      id,
      spot,
      plush,
      activity,
      item,
      shadow,
      attention: createAttention(100 + n * 7),
      age: -(n % 3) * 0.12,
      leaving: -1,
      phase: n * 1.9,
    });
  };

  const act = (sub: Sub, time: number): void => {
    const [right, left] = arms;
    const t = time + sub.phase * 3;
    for (const arm of arms) {
      arm.lift = sub.plush.skeleton.rest - 0.3;
      arm.reach = 0.3;
      arm.bend = 0.3;
      arm.curl = 0;
      arm.stretch = 1;
    }
    bend.twist = bend.pitch = bend.roll = bend.perk = 0;
    const face = sub.plush.face;
    face.look.value.set(sub.attention.dart.x, sub.attention.dart.y);
    face.brows.value.set(0, 0);
    face.mouth.value.set(0, 0.6, 0, 0);
    let lid = 0;
    switch (sub.activity) {
      case "typing":
        for (const [i, arm] of arms.entries()) {
          arm.lift = -0.85 - sub.attention.tap(i as 0 | 1) * 0.25;
          arm.reach = 1.25;
          arm.stretch = 1.2;
        }
        bend.pitch = 0.2;
        face.look.value.y -= 0.6;
        face.brows.value.set(-0.2, -0.4);
        break;
      case "reading":
        for (const arm of arms) {
          arm.lift = -0.5;
          arm.reach = 1.2;
          arm.bend = 0.5;
          arm.stretch = 1.15;
        }
        bend.pitch = 0.08 + Math.sin(t * 0.7) * 0.05;
        face.look.value.set(((t * 0.55) % 1) * 1.2 - 0.6, -0.55);
        face.mouth.value.y = 0.2;
        break;
      case "hammering": {
        const beat = (t * 1.25) % 1;
        const up = beat < 0.75 ? Math.sin((beat / 0.75) * Math.PI * 0.5) : 1 - (beat - 0.75) * 4;
        right.lift = -0.75 + up * 1.4;
        right.reach = 1.1;
        right.stretch = 1.2;
        left.reach = 0.9;
        bend.pitch = 0.16 - up * 0.14;
        face.look.value.set(0.2, -0.6);
        face.brows.value.set(-0.1, -0.6);
        face.mouth.value.y = -0.05;
        break;
      }
      case "writing":
        right.lift = -0.8 + Math.sin(t * 11) * 0.07;
        right.reach = 1.3 + Math.cos(t * 9) * 0.1;
        right.stretch = 1.2;
        left.reach = 0.8;
        left.lift = -0.7;
        bend.pitch = 0.18;
        bend.roll = 0.06;
        face.look.value.set(Math.sin(t * 1.3) * 0.3, -0.65);
        lid = 0.15;
        break;
      case "pondering":
        right.lift = -0.4;
        right.reach = 1.55;
        right.bend = 0.9 + Math.max(0, Math.sin(t * 9)) * 0.25 * (Math.sin(t * 0.9) > 0.3 ? 1 : 0);
        right.stretch = 1.15;
        bend.roll = Math.sin(t * 0.5) * 0.14;
        face.look.value.set(-0.6, 0.7);
        face.brows.value.set(0.5, 0.3);
        face.mouth.value.set(0, 0.05, 0, 0.04);
        break;
      case "waving": {
        const wave = Math.max(0, Math.sin(t * 0.8));
        right.lift = -0.4 + wave * (1.4 + Math.sin(t * 11) * 0.35);
        bend.roll = Math.sin(t * 1.6) * 0.1;
        bend.twist = Math.sin(t * 0.55) * 0.3;
        face.mouth.value.set(wave * 0.25, 0.9, 0, 0);
        face.lids.value.y = wave * 0.7;
        break;
      }
    }
    face.lids.value.set(
      Math.max(lid, sub.attention.blink),
      sub.activity === "waving" ? face.lids.value.y : 0,
    );
  };

  return {
    set(list: ReadonlyArray<{ id: string }>): void {
      for (const sub of subs)
        if (sub.leaving < 0 && !list.some((item) => item.id === sub.id)) sub.leaving = 0;
      for (const item of list) if (!subs.some((sub) => sub.id === item.id)) add(item.id);
    },
    update(time: number, dt: number): void {
      for (const sub of subs) {
        sub.age += dt;
        sub.attention.update(dt, sub.activity === "typing", silent);
        act(sub, time);
        const spot = SPOTS[sub.spot]!;
        // Popping in overshoots; on the way out it waves, crouches and goes.
        const u = Math.min(1, Math.max(0, sub.age / 0.55));
        let size = 1 + 2.6 * (u - 1) ** 3 + 1.6 * (u - 1) ** 2;
        let lift = u < 1 ? Math.sin(u * Math.PI) * 0.05 : 0;
        if (sub.leaving >= 0) {
          sub.leaving += dt;
          const out = sub.leaving;
          arms[0].lift = 1 + Math.sin(out * 14) * 0.35;
          arms[0].reach = 0.3;
          sub.plush.face.mouth.value.set(0.2, 1, 0, 0);
          const gone = Math.max(0, (out - 0.9) / 0.3);
          size *= Math.max(0, 1 + gone * 0.7 - gone * gone * 1.7);
          lift += gone * 0.05;
        }
        sub.plush.skeleton.pose(arms[0], arms[1], bend);
        const squash =
          1 +
          Math.sin(time * 2.1 + sub.phase) * 0.02 +
          (u < 1 ? Math.sin(u * Math.PI * 2) * 0.12 : 0);
        const scale = sub.plush.scale * Math.max(0.001, size);
        sub.plush.pivot.scale.set(scale * (2 - squash), scale * squash, scale * (2 - squash));
        sub.plush.pivot.position.set(spot.at[0], spot.at[1] + lift, spot.at[2]);
        sub.plush.pivot.rotation.y = spot.yaw;
        if (sub.item) {
          sub.item.position.set(spot.at[0], spot.at[1], spot.at[2]);
          sub.item.rotation.y = spot.yaw;
          sub.item.scale.setScalar(Math.max(0.001, size));
        }
      }
      if (!subs.some((sub) => sub.leaving > 1.2)) return;
      subs = subs.filter((sub) => {
        if (sub.leaving <= 1.2) return true;
        sub.plush.pivot.removeFromParent();
        sub.item?.removeFromParent();
        sub.shadow.removeFromParent();
        sub.shadow.geometry.dispose();
        (sub.shadow.material as Material).dispose();
        return false;
      });
    },
  };
}
