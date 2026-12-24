/** The chats as books face out: pressed, a book comes out of its row and opens. Lamps mark the busy ones. */
import {
  AdditiveBlending,
  Box3,
  BoxGeometry,
  CanvasTexture,
  Color,
  ConeGeometry,
  CylinderGeometry,
  Euler,
  Group,
  InstancedMesh,
  Matrix4,
  Mesh,
  MeshBasicMaterial,
  PlaneGeometry,
  Quaternion,
  SphereGeometry,
  Vector3,
} from "three";
import { mergeGeometries } from "three/examples/jsm/utils/BufferGeometryUtils.js";
import type { Touch } from "../contracts";
import { shaded } from "../room/shaded";
import { createBooks } from "./books";
import { type Atlas, feltOf } from "./covers";
import { BOOK, bookSpot } from "./library-statics";

/** The books a page shows; the first place stays empty for the blank one. */
export const PAGE = 17;
const PLACES = PAGE + 1;
const PULL = 0.35;
const OUT = 0.12;
const PAPER = new Color(0xe9dcbc);
const LAMPS = { work: new Color(0xffffff), asks: new Color(1, 0.42, 0.36) } as const;

export type Lamp = keyof typeof LAMPS | undefined;
export interface Shown {
  id: string;
  title: string;
  /** When it was last worked on. */
  when: string;
}

/** Where the book at place `i` stands: leaning back a little. */
export function bookMatrix(i: number): Matrix4 {
  const { x, y, z, yaw } = bookSpot(i);
  return new Matrix4().compose(
    new Vector3(x, y, z),
    new Quaternion().setFromEuler(new Euler(-0.07, yaw, 0, "YXZ")),
    new Vector3(1, 1, 1),
  );
}

/** A small lamp clipped to the head of a book, and its glow. */
function lamps() {
  const clip = shaded(new BoxGeometry(0.02, 0.028, 0.014), 0xc99a55);
  const neck = shaded(new CylinderGeometry(0.003, 0.003, 0.038, 6), 0xc99a55)
    .rotateX(0.75)
    .translate(0, 0.026, 0.012);
  const shade = shaded(new ConeGeometry(0.022, 0.024, 14, 1, true), 0xe8a45c, false, true)
    .rotateX(0.45)
    .translate(0, 0.043, 0.026);
  const bulb = shaded(new SphereGeometry(0.0085, 10, 8), 0xffe0b0, true).translate(0, 0.033, 0.03);
  // Large enough to be seen for what it is from the chair.
  const geometry = mergeGeometries([clip, neck, shade, bulb])!.scale(1.5, 1.5, 1.5);
  const body = new InstancedMesh(
    geometry,
    new MeshBasicMaterial({ vertexColors: true, toneMapped: false, side: 2 }),
    PLACES,
  );
  const canvas = document.createElement("canvas");
  canvas.width = canvas.height = 64;
  const g = canvas.getContext("2d")!;
  const soft = g.createRadialGradient(32, 32, 0, 32, 32, 32);
  soft.addColorStop(0, "rgba(255,190,110,0.8)");
  soft.addColorStop(0.4, "rgba(255,160,80,0.25)");
  soft.addColorStop(1, "rgba(255,150,70,0)");
  g.fillStyle = soft;
  g.fillRect(0, 0, 64, 64);
  const halo = new InstancedMesh(
    new PlaneGeometry(0.15, 0.15),
    new MeshBasicMaterial({
      map: new CanvasTexture(canvas),
      transparent: true,
      depthWrite: false,
      toneMapped: false,
      blending: AdditiveBlending,
    }),
    PLACES,
  );
  halo.renderOrder = 2;
  body.frustumCulled = halo.frustumCulled = false;
  body.count = halo.count = 0;
  return { body, halo };
}

/** A soft warm outline where a book is missing. */
function outline(): Mesh<PlaneGeometry, MeshBasicMaterial> {
  const canvas = document.createElement("canvas");
  canvas.width = 220;
  canvas.height = 280;
  const g = canvas.getContext("2d")!;
  g.strokeStyle = "rgba(255,190,110,0.95)";
  g.shadowColor = "rgba(255,160,80,1)";
  g.lineWidth = 5;
  for (const blur of [18, 8]) {
    g.shadowBlur = blur;
    g.beginPath();
    g.roundRect(20, 20, 180, 240, 10);
    g.stroke();
  }
  const mesh = new Mesh(
    new PlaneGeometry(0.212, 0.272),
    new MeshBasicMaterial({
      map: new CanvasTexture(canvas),
      transparent: true,
      depthWrite: false,
      toneMapped: false,
      blending: AdditiveBlending,
    }),
  );
  mesh.renderOrder = 2;
  return mesh;
}

export function createShelf(options: { touch: Touch; atlas: Atlas; press(chat: Shown): boolean }) {
  const { atlas } = options;
  const object = new Group();
  const material = new MeshBasicMaterial({
    map: atlas.texture,
    vertexColors: true,
    toneMapped: false,
  });
  const books = createBooks(PLACES, BOOK.width, BOOK.height, BOOK.depth);
  const row = new Mesh(books.geometry, material);
  row.frustumCulled = false;
  const felt = new Color();
  const chats: Array<Shown | undefined> = [];
  const lit: Lamp[] = [];
  const matrices = Array.from({ length: PLACES }, (_, i) => bookMatrix(i));

  // The one book that moves: its pages and its cover, which swings.
  const pages = createBooks(1, BOOK.width, BOOK.height, BOOK.depth - 0.006);
  const cover = createBooks(1, BOOK.width, BOOK.height, 0.006);
  const pagesMesh = new Mesh(pages.geometry, material);
  pagesMesh.position.z = -0.003;
  const coverMesh = new Mesh(cover.geometry, material);
  coverMesh.position.set(BOOK.width / 2, 0, 0.003);
  const hinge = new Group();
  hinge.position.set(-BOOK.width / 2, 0, BOOK.depth / 2 - 0.006);
  hinge.add(coverMesh);
  const mover = new Group();
  mover.add(pagesMesh, hinge);
  mover.visible = false;
  const still = new Matrix4();
  const lamp = lamps();
  const glow = outline();
  glow.position.set(0, 0, -BOOK.depth / 2).applyMatrix4(matrices[0]!);
  glow.quaternion.setFromRotationMatrix(matrices[0]!);
  object.add(glow, row, mover, lamp.body, lamp.halo);

  let pulled = -1;
  let age = 0;
  const home = new Vector3();
  const out = new Vector3();

  const front = [
    new Box3(
      new Vector3(-BOOK.width / 2, -BOOK.height / 2, -0.004),
      new Vector3(BOOK.width / 2, BOOK.height / 2, 0),
    ),
  ];
  const hits = matrices.map((matrix, i) => {
    const hit = new Group();
    hit.position.set(0, 0, BOOK.depth / 2 + 0.002).applyMatrix4(matrix);
    hit.quaternion.setFromRotationMatrix(matrix);
    hit.visible = false;
    object.add(hit);
    options.touch.add({
      object: hit,
      spots: () => front,
      snap: 4,
      press(hand) {
        const chat = chats[i];
        if (!chat || pulled >= 0 || !options.press(chat)) return;
        hand.haptic(0.5, 25);
        pull(i, chat);
      },
    });
    return hit;
  });

  function write(i: number): void {
    const chat = chats[i];
    if (!chat || i === pulled) books.hide(i);
    else books.write(i, matrices[i]!, i, felt.set(feltOf(chat.id).felt));
  }

  function pull(i: number, chat: Shown): void {
    pulled = i;
    age = 0;
    felt.set(feltOf(chat.id).felt);
    pages.write(0, still, PAPER, felt);
    cover.write(0, still, i, felt);
    pages.commit();
    cover.commit();
    mover.position.setFromMatrixPosition(matrices[i]!);
    mover.quaternion.setFromRotationMatrix(matrices[i]!);
    home.copy(mover.position);
    out.set(0, 0, 1).applyQuaternion(mover.quaternion);
    hinge.rotation.y = 0;
    mover.visible = true;
    write(i);
    books.commit();
  }

  function light(): void {
    let n = 0;
    for (let i = 0; i < PLACES; i++) {
      const kind = lit[i];
      if (!kind || !chats[i]) continue;
      const at = still
        .copy(matrices[i]!)
        .multiply(move.makeTranslation(0.055, BOOK.height / 2 - 0.022, BOOK.depth / 2));
      lamp.body.setMatrixAt(n, at);
      lamp.body.setColorAt(n, LAMPS[kind]);
      at.multiply(move.makeTranslation(0, 0.05, 0.054));
      lamp.halo.setMatrixAt(n, at);
      lamp.halo.setColorAt(n, LAMPS[kind]);
      n++;
    }
    still.identity();
    for (const mesh of [lamp.body, lamp.halo]) {
      mesh.count = n;
      mesh.instanceMatrix.needsUpdate = true;
      if (mesh.instanceColor) mesh.instanceColor.needsUpdate = true;
    }
  }
  const move = new Matrix4();

  return {
    object,
    /** What every book is drawn with. */
    material,
    /** The warm outline of the empty place, 0 to 1. */
    outline(level: number): void {
      glow.material.opacity = level;
      glow.visible = level > 0;
    },
    /** The chat at place `i`, 1 to PAGE, or none. Call `commit` after a run of these. */
    set(i: number, chat: Shown | undefined, lampKind: Lamp): void {
      const changed = chat && atlas.paint(i, feltOf(chat.id), chat.title, chat.when);
      const other = chats[i]?.id !== chat?.id;
      chats[i] = chat;
      lit[i] = lampKind;
      hits[i]!.visible = chat !== undefined;
      if (changed || other) write(i);
    },
    commit(): void {
      books.commit();
      light();
    },
    /** Every book back in its row. */
    shut(): void {
      if (pulled < 0) return;
      const was = pulled;
      pulled = -1;
      mover.visible = false;
      write(was);
      books.commit();
    },
    update(dt: number): void {
      if (pulled < 0 || age >= PULL) return;
      age = Math.min(PULL, age + dt);
      const k = age / PULL;
      const eased = k * k * (3 - 2 * k);
      mover.position.copy(home).addScaledVector(out, OUT * eased);
      hinge.rotation.y = -0.62 * Math.max(0, eased * 1.6 - 0.6);
    },
  };
}
export type Shelf = ReturnType<typeof createShelf>;
