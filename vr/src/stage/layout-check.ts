/** What the person could not see or read, as text for the author. */
import * as THREE from "three";
import { CODE_SIZE } from "./media/code";
import type { TextSpec } from "./protocol";
import { VOLUME } from "./protocol";
import type { Sheet } from "./sheets";
import type { View } from "./view";

/** Smallest capital letter, in degrees, that reads without effort. */
const READABLE = 0.66;
const cm = (metres: number) => `${Math.max(1, Math.round(metres * 100))} cm`;

interface Thing {
  id: number;
  label: string;
  points: THREE.Vector3[];
  /** Larger boxes around everything, for the volume. */
  box: THREE.Box3;
}

/** Sheets are judged where they are heading, at full size. */
function pageThing(sheet: Sheet): Thing & { matrix: THREE.Matrix4 } {
  const { position, quaternion, scale } = sheet.target;
  const matrix = new THREE.Matrix4().compose(position, quaternion, scale);
  const { w, h } = sheet;
  const points: THREE.Vector3[] = [];
  for (let i = 0; i < 5; i++)
    for (let j = 0; j < 3; j++)
      points.push(
        new THREE.Vector3((i / 4 - 0.5) * w * 0.94, (j / 2 - 0.5) * h * 0.9, 0.006).applyMatrix4(
          matrix,
        ),
      );
  const box = new THREE.Box3(
    new THREE.Vector3(-w / 2, -h / 2, 0),
    new THREE.Vector3(w / 2, h / 2, 0),
  ).applyMatrix4(matrix);
  return { id: sheet.id, label: sheet.label, points, box, matrix };
}

/** `busy`: objects move() is carrying; their place is not judged yet. */
export function checkLayout(view: View, eye: THREE.Vector3, busy: number[]): string[] {
  const problems: string[] = [];
  const pages = [...view.sheets.all.values()].filter(
    (s) => s.visible && s.kind !== "lift" && !view.sheets.over(s),
  );
  const things = pages.map(pageThing);

  const meshes: (Thing & { name: string })[] = [];
  view.root.updateMatrixWorld();
  for (const [id, top] of view.meshes.tops) {
    if (!top.group.visible) continue;
    const box = view.boxOf(id).clone();
    if (box.isEmpty()) continue;
    const entry = view.meshes.all.get(top.group.children[0]!.userData.stageId as number)!;
    const label = entry.name
      ? `"${entry.name}"`
      : entry.at
        ? `the object made at line ${entry.at}`
        : "a mesh";
    const c = box.getCenter(new THREE.Vector3());
    const points = [c];
    for (let i = 0; i < 8; i++) {
      points.push(
        new THREE.Vector3(
          i & 1 ? box.max.x : box.min.x,
          i & 2 ? box.max.y : box.min.y,
          i & 4 ? box.max.z : box.min.z,
        ).lerp(c, 0.3),
      );
    }
    meshes.push({ id, label, points, box, name: entry.name });

    const moved =
      entry.first.distanceToSquared(
        new THREE.Vector3().setFromMatrixPosition(entry.object.matrix),
      ) > 1e-5;
    if (moved || busy.includes(id)) continue;
    if (box.min.y < -0.012)
      problems.push(`${label} is sunk ${cm(-box.min.y)} into the table; set its bottom at y = 0`);
    const rests = [...view.meshes.tops.keys()].some((other) => {
      if (other === id) return false;
      const under = view.boxOf(other);
      return (
        !under.isEmpty() &&
        under.min.y < box.min.y &&
        under.max.y > box.min.y - 0.015 &&
        under.min.x < box.max.x &&
        under.max.x > box.min.x &&
        under.min.z < box.max.z &&
        under.max.z > box.min.z
      );
    });
    if (box.min.y > 0.015 && !rests)
      problems.push(`${label} floats ${cm(box.min.y)} above the table with nothing under it`);
  }

  for (const thing of [...things, ...meshes]) {
    // The stage fits what it lays out itself; only what the author placed is judged.
    if (busy.includes(thing.id) || view.sheets.all.get(thing.id)?.state.managed) continue;
    const { min, max } = thing.box;
    const over: [string, number][] = [
      ["left", -VOLUME.x - min.x],
      ["right", max.x - VOLUME.x],
      ["top", max.y - VOLUME.y],
      ["back", -VOLUME.z - min.z],
      ["front", max.z - VOLUME.z],
      ["bottom", -0.015 - min.y],
    ];
    for (const [side, by] of over)
      if (by > 0.012 && !(side === "bottom" && meshes.includes(thing as (typeof meshes)[number])))
        problems.push(
          `${thing.label} reaches ${cm(by)} past the ${side} of the stage (1.1 wide, 0.6 high, 0.5 deep)`,
        );
  }
  // Small print, measured from the seat.
  for (const sheet of pages) {
    if (sheet.kind !== "text" && sheet.kind !== "code") continue;
    const em = sheet.kind === "code" ? CODE_SIZE : (sheet.spec as TextSpec).size;
    // The author's own scale counts; how far the stage shrinks a crowded table does not.
    const degrees =
      (Math.atan2(
        (em * 0.71 * sheet.target.scale.y) / sheet.target.layout,
        eye.distanceTo(sheet.target.position),
      ) *
        180) /
      Math.PI;
    if (degrees < READABLE)
      problems.push(
        `${sheet.label} has letters ${degrees.toFixed(1)} degrees tall from the seat, at least 0.7 is needed; make it larger or bring it closer`,
      );
  }

  const inverse = new THREE.Matrix4();
  const from = new THREE.Vector3();
  const to = new THREE.Vector3();
  const raycaster = new THREE.Raycaster();
  /** The label of what stands between the eye and the point. */
  const blocker = (point: THREE.Vector3, self: number): string | undefined => {
    for (const page of things) {
      if (page.id === self) continue;
      inverse.copy(page.matrix).invert();
      from.copy(eye).applyMatrix4(inverse);
      to.copy(point).applyMatrix4(inverse);
      if (from.z * to.z >= 0) continue;
      const t = from.z / (from.z - to.z);
      if (t > 0.995) continue;
      from.lerp(to, t);
      const sheet = view.sheets.all.get(page.id)!;
      if (Math.abs(from.x) < sheet.w / 2 && Math.abs(from.y) < sheet.h / 2) return page.label;
    }
    // The ray test runs in world space; the view hangs under the anchor.
    const origin = view.root.localToWorld(eye.clone());
    const target = view.root.localToWorld(point.clone());
    raycaster.set(origin, target.clone().sub(origin).normalize());
    raycaster.far = origin.distanceTo(target) - 0.005;
    const [hit] = raycaster.intersectObject(view.meshes.root, true);
    if (!hit) return undefined;
    const entry = view.meshes.all.get(hit.object.userData.stageId as number);
    if (!entry || entry.state.top === self || !hit.object.visible) return undefined;
    return meshes.find((m) => m.id === entry.state.top)?.label;
  };
  for (const thing of [...things, ...meshes]) {
    if (busy.includes(thing.id)) continue;
    const blockers = thing.points.map((p) => blocker(p, thing.id)).filter((b) => b !== undefined);
    const share = blockers.length / thing.points.length;
    const page = things.includes(thing as (typeof things)[number]);
    if (share > (page ? 0.12 : 0.95)) {
      problems.push(
        `${thing.label} is ${Math.round(share * 100)} percent hidden from the person's seat behind ${blockers[0]}`,
      );
    }
  }
  return problems;
}
