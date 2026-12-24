import * as THREE from "three";
import { type Surface, settle } from "../surface";
import { arrange, type Item } from "./layout";
import { type CodeSheet, codeSheet } from "./media/code";
import { loadPicture, pictureSurface } from "./media/picture";
import { textSurface } from "./media/text";
import type { CodeSpec, LiftSpec, PictureSpec, TextSpec } from "./protocol";
import type { NodeState, NodeUpdate } from "./validate";

export interface Sheet {
  id: number;
  kind: "text" | "code" | "picture" | "lift";
  surface: Surface;
  /** Size in metres. */
  w: number;
  h: number;
  spec: TextSpec | CodeSpec | PictureSpec | LiftSpec;
  /** How an error names it. */
  label: string;
  state: NodeState;
  /** The author's own transform. */
  guest: THREE.Matrix4;
  visible: boolean;
  code?: CodeSheet;
  /** Where it is heading, and where it is now. */
  target: {
    position: THREE.Vector3;
    quaternion: THREE.Quaternion;
    scale: THREE.Vector3;
    layout: number;
  };
  now: { position: THREE.Vector3; quaternion: THREE.Quaternion; scale: THREE.Vector3 };
  born: number;
  /** Set while a hand holds it. */
  held?: { position: THREE.Vector3; quaternion: THREE.Quaternion };
}

const GROW_MS = 350;
const STAGGER_MS = 140;

const vector = () => new THREE.Vector3();
const pose = () => ({
  position: vector(),
  quaternion: new THREE.Quaternion(),
  scale: new THREE.Vector3(1, 1, 1),
});

export interface Sheets {
  root: THREE.Group;
  /** The step being told. What belongs to earlier ones leaves the table. */
  readonly current: number;
  /** The board belongs to an earlier step and is leaving or gone. */
  over(sheet: Sheet): boolean;
  all: Map<number, Sheet>;
  /** Draws what new nodes need, which takes fonts and pictures; call before apply(). */
  prepare(nodes: NodeUpdate[], signal: AbortSignal): Promise<void>;
  apply(node: NodeUpdate): void;
  remove(id: number): boolean;
  /** Recomposes; returns the new places of the objects the stage manages. */
  compose(eye: THREE.Vector3, final: boolean, now: number): [number, number, number, number][];
  /** Moves every sheet towards its place; true while something moves. */
  advance(now: number, dt: number): boolean;
  dispose(): void;
}

export function createSheets(pictures: Readonly<Record<string, string>>): Sheets {
  const root = new THREE.Group();
  const all = new Map<number, Sheet>();
  const ready = new Map<number, { surface: Surface; code?: CodeSheet }>();
  const images = new Map<string, Promise<ImageBitmap>>();
  const local = new THREE.Matrix4();
  const turn = new THREE.Euler(0, 0, 0, "YXZ");
  const spare = pose();
  const none = new THREE.Vector3();
  let dirty = true;
  let current = 1;

  /** Things added before the first sentence belong to it; a page stays as long as a line lifted from it. */
  const stepOf = (sheet: Sheet): number => {
    let step = Math.max(1, sheet.state.step);
    if (sheet.kind === "code")
      for (const s of all.values())
        if (s.kind === "lift" && (s.spec as LiftSpec).of === sheet.id)
          step = Math.max(step, s.state.step);
    return step;
  };
  /** What the person holds stays until they let go. */
  const over = (sheet: Sheet) => !sheet.held && stepOf(sheet) < current;

  const prepare = async (nodes: NodeUpdate[], signal: AbortSignal) => {
    for (const node of nodes) {
      if (node.kind === "text")
        ready.set(node.id, { surface: await textSurface(node.spec as TextSpec) });
      else if (node.kind === "code") {
        const code = await codeSheet(node.spec as CodeSpec);
        ready.set(node.id, { surface: code.surface, code });
      } else if (node.kind === "picture") {
        const spec = node.spec as PictureSpec;
        let image = images.get(spec.name);
        if (!image) {
          image = loadPicture(spec.name, pictures[spec.name]!, signal);
          images.set(spec.name, image);
        }
        ready.set(node.id, { surface: pictureSurface(spec, await image) });
      } else if (node.kind === "lift") {
        const { of, line } = node.spec as LiftSpec;
        const page = ready.get(of)?.code ?? all.get(of)?.code;
        if (!page) throw new Error("lift: the code sheet is gone");
        ready.set(node.id, { surface: page.strip(line) });
      }
    }
  };

  const measure = (sheet: Sheet) => {
    sheet.w = sheet.surface.width / 1000;
    sheet.h = sheet.surface.height / 1000;
  };

  /** The page opens room around lifted lines and shows where they came from. */
  const openPage = (of: number) => {
    const page = all.get(of);
    if (!page?.code) return;
    page.code.open(
      new Set(
        [...all.values()]
          .filter((s) => s.kind === "lift" && (s.spec as LiftSpec).of === of)
          .map((s) => (s.spec as LiftSpec).line),
      ),
    );
    measure(page);
  };

  const labelOf = (node: NodeUpdate) => {
    const line = node.at ? ` (line ${node.at})` : "";
    if (node.kind === "text") return `text "${node.name!.slice(0, 24)}"${line}`;
    if (node.kind === "picture") return `picture "${(node.spec as PictureSpec).name}"${line}`;
    return `${node.kind === "lift" ? "lifted line" : "code sheet"}${line}`;
  };

  const write = (sheet: Sheet, now: number) => {
    const t = Math.min(1, Math.max(0, (now - sheet.born) / GROW_MS));
    const back = settle(t);
    const grow = t === 0 ? 0.001 : 0.7 + 0.3 * back;
    spare.position.copy(sheet.now.position).y -= 0.07 * (1 - back);
    spare.scale.copy(sheet.now.scale).multiplyScalar(grow);
    sheet.surface.object.matrix.compose(spare.position, sheet.now.quaternion, spare.scale);
    sheet.surface.object.matrixWorldNeedsUpdate = true;
    return t < 1;
  };

  /** A lifted line stays with its page: home over its place, then the author's offset from there. */
  const follow = (sheet: Sheet) => {
    const { of, line } = sheet.spec as LiftSpec;
    const page = all.get(of);
    if (!page?.code) return;
    const matrix = sheet.surface.object.matrix;
    matrix.copy(page.surface.object.matrix);
    matrix.multiply(local.makeTranslation(0, page.code.lineY(line), 0.004)).multiply(sheet.guest);
    sheet.surface.object.matrixWorldNeedsUpdate = true;
    sheet.surface.object.visible = sheet.visible && page.surface.object.visible;
  };

  return {
    root,
    all,
    get current() {
      return current;
    },
    over,
    prepare,
    apply(node) {
      let sheet = all.get(node.id);
      if (!sheet) {
        const made = ready.get(node.id);
        if (!made) return;
        ready.delete(node.id);
        sheet = {
          id: node.id,
          kind: node.kind as Sheet["kind"],
          ...made,
          spec: node.spec!,
          label: labelOf(node),
          state: node.state!,
          guest: new THREE.Matrix4(),
          visible: true,
          target: { ...pose(), layout: 1 },
          now: pose(),
          born: -1,
          w: made.surface.width / 1000,
          h: made.surface.height / 1000,
        };
        all.set(node.id, sheet);
        const object = sheet.surface.object;
        object.matrixAutoUpdate = false;
        object.matrix.makeScale(0, 0, 0);
        object.userData.stageId = node.id;
        root.add(object);
        if (sheet.kind === "lift") openPage((sheet.spec as LiftSpec).of);
      }
      if (node.state) sheet.state = node.state;
      if (node.matrix) sheet.guest.fromArray(node.matrix);
      if (node.visible !== undefined) sheet.visible = node.visible;
      dirty = true;
    },
    remove(id) {
      const sheet = all.get(id);
      if (!sheet) return false;
      all.delete(id);
      sheet.surface.dispose();
      if (sheet.kind === "lift") openPage((sheet.spec as LiftSpec).of);
      dirty = true;
      return true;
    },
    compose(eye, final, now) {
      current = Math.max(1, ...[...all.values()].map((s) => s.state.step));
      const items: Item[] = [];
      for (const s of all.values()) {
        if (s.kind === "lift" || !s.visible || !s.state.managed || stepOf(s) < current) continue;
        items.push({
          id: s.id,
          sentence: s.kind === "text" && (s.spec as TextSpec).sentence,
          w: s.w,
          h: s.h,
        });
      }
      const places = arrange(items, final && current > 1, eye);
      const homes: [number, number, number, number][] = [];
      let fresh = 0;
      for (const sheet of all.values()) {
        if (sheet.kind === "lift") continue;
        const { target } = sheet;
        // An earlier board shrinks away where it stands.
        if (stepOf(sheet) < current && sheet.born >= 0) continue;
        const slot = places.get(sheet.id);
        sheet.guest.decompose(spare.position, spare.quaternion, spare.scale);
        target.position.copy(slot ?? spare.position);
        target.layout = slot?.scale ?? 1;
        target.scale.copy(spare.scale).multiplyScalar(target.layout);
        if (slot) homes.push([sheet.id, slot.x, slot.y, slot.z]);
        if (sheet.state.turned) target.quaternion.copy(spare.quaternion);
        else {
          // Faces the head exactly: level, never rolled, tipped back towards the eyes.
          const dx = eye.x - target.position.x;
          const dz = eye.z - target.position.z;
          target.quaternion.setFromEuler(
            turn.set(
              -Math.atan2(eye.y - target.position.y, Math.hypot(dx, dz)),
              Math.atan2(dx, dz),
              0,
            ),
          );
        }
        if (sheet.born < 0 && sheet.visible) {
          sheet.born = now + fresh++ * STAGGER_MS;
          sheet.now.position.copy(target.position);
          sheet.now.quaternion.copy(target.quaternion);
          sheet.now.scale.copy(target.scale);
          write(sheet, now);
        }
      }
      dirty = true;
      return homes;
    },
    advance(now, dt) {
      let moving = false;
      const k = 1 - Math.exp(-dt * 10);
      for (const sheet of all.values()) {
        if (sheet.kind === "lift" || sheet.born < 0) continue;
        const goal = sheet.held ?? sheet.target;
        const growing = now - sheet.born < GROW_MS + 50;
        const size = over(sheet) ? none : sheet.target.scale;
        sheet.surface.object.visible = sheet.visible && (size !== none || sheet.now.scale.x > 0.02);
        const far =
          sheet.now.position.distanceToSquared(goal.position) > 1e-8 ||
          sheet.now.quaternion.angleTo(goal.quaternion) > 1e-3 ||
          sheet.now.scale.distanceToSquared(size) > 1e-7;
        if (!far && !growing && !dirty) continue;
        if (far) {
          sheet.now.position.lerp(goal.position, k);
          sheet.now.quaternion.slerp(goal.quaternion, k);
          sheet.now.scale.lerp(size, k);
        }
        write(sheet, now);
        moving = true;
      }
      for (const sheet of all.values()) if (sheet.kind === "lift") follow(sheet);
      dirty = false;
      return moving;
    },
    dispose() {
      for (const sheet of all.values()) sheet.surface.dispose();
      all.clear();
      for (const made of ready.values()) made.surface.dispose();
      ready.clear();
      for (const image of images.values())
        void image.then(
          (bitmap) => bitmap.close(),
          () => {},
        );
      root.removeFromParent();
    },
  };
}
