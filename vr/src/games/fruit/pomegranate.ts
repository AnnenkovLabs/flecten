// The finale: a great pomegranate floats up before the person, every swing through it tears it further open,
// and on the last chord it bursts into glowing seeds and a wave of juice.
import { Color, Mesh, type ShaderMaterial, Vector3, type Vector4 } from "three";
import type { Frame } from "../../contracts";
import { sweep } from "../cut";
import { seeded } from "../random";
import type { Song } from "../songs";
import type { Kit, Place, Target } from "../types";
import { fruitGeometry } from "./geometry";
import type { Juice } from "./juice";
import { POMEGRANATE } from "./kinds";
import { fruitMaterial, GASHES } from "./material";
import type { Splash } from "./splash";
import type { Wet } from "./wet";

/** Metres in front of the person, and below the eyes. */
const AHEAD = 1.2;
const BELOW = 0.42;
const RISE = 1.4;
/** Grown past life, so that it is the thing in front of you. */
const GREAT = POMEGRANATE.grow;
/** Seconds after which the same stroke of the same hand counts again. */
const AGAIN = 0.12;

export interface Pomegranate {
  object: Mesh;
  /** It comes at song second `from` and bursts at `burst`. */
  begin(place: Place, song: Song, from: number, burst: number): void;
  /** The end has moved, as when the work outside is done. */
  hurry(from: number, burst: number): void;
  update(frame: Frame, dt: number, at: number): void;
  targets(into: Target[], n: number, at: number): number;
  clear(): void;
}

interface Parts {
  juice: Juice;
  splash: Splash;
  wet: Wet;
}

export function createPomegranate(kit: Kit, { juice, splash, wet }: Parts): Pomegranate {
  const random = seeded(61);
  const geometry = fruitGeometry(POMEGRANATE);
  const material: ShaderMaterial = fruitMaterial(POMEGRANATE, "gash");
  const object = new Mesh(geometry, material);
  object.frustumCulled = false;
  object.visible = false;
  const planes = material.uniforms.gashPlane!.value as Vector4[];
  const marks = material.uniforms.gashAt!.value as Vector4[];
  const size = new Vector3(POMEGRANATE.r, POMEGRANATE.h, POMEGRANATE.r).multiplyScalar(GREAT);
  const home = new Vector3();
  const at = new Vector3();
  const local = new Vector3();
  const eye = new Vector3();
  const out = new Vector3();
  const velocity = new Vector3();
  const edge = new Vector3();
  const juiceTone = new Color(POMEGRANATE.juice);
  const seed = new Color(0xff2a4a);
  /** Crimson, ruby and dark wine, in turn. */
  const wines = [new Color(POMEGRANATE.juice), new Color(0xd8104c), new Color(0x640824)];
  const last = [0, 1].map(() => ({ time: -9, way: new Vector3() }));
  let song: Song;
  let from = 0;
  let end = 0;
  let count = 0;
  let shake = 0;
  let clock = 0;
  let pour = 0;
  let done = false;

  const gash = (
    hand: number,
    normal: Vector3,
    offset: number,
    swing: Vector3,
    frame: Frame,
  ): void => {
    const slot = count % GASHES;
    count++;
    // The point of the cut plane that faces the eyes, out on the skin.
    eye.copy(frame.head.position);
    object.worldToLocal(eye).normalize();
    local.copy(eye).addScaledVector(normal, offset - eye.dot(normal));
    local.normalize().multiplyScalar(POMEGRANATE.r);
    local.x += (random() - 0.5) * 0.09;
    local.y += (random() - 0.5) * 0.09;
    planes[slot]!.set(normal.x, normal.y, normal.z, normal.dot(local));
    marks[slot]!.set(local.x, local.y, local.z, 0.55 + Math.min(0.45, count * 0.06));
    shake = 1;
    out.copy(local);
    object.localToWorld(out);
    const sword = kit.swords.list[hand]!;
    // Little juice per gash, so the fruit stays in sight; the wall is painted every third one.
    splash.cut(
      POMEGRANATE,
      out,
      swing,
      edge.subVectors(sword.tip, sword.base).normalize(),
      sword.speed,
      0.36,
    );
    splash.burst(out, seed, 14, 1.7, 0.05);
    if (count % 3 === 1) splash.paint(out, swing, wines[count % 3]!, 2, 0.2, 0.7);
    wet.blade(hand, juiceTone);
    kit.swords.flare(hand);
    const rise = Math.min(18, count);
    kit.effects.play("cutShell", 0.7, 0, 1 + rise * 0.045);
    kit.effects.play("cutSoft", 0.6, 0.02, 0.8 + rise * 0.04);
    kit.music.note(song.melody(clock) - 7 + rise, 0, 0.5);
    kit.buzz(hand, "crunch", 1);
  };

  const burst = (): void => {
    done = true;
    object.visible = false;
    for (let i = 0; i < 380; i++) {
      velocity.set(random() * 2 - 1, random() * 2 - 0.55, random() * 2 - 1.15).normalize();
      velocity.multiplyScalar(1.2 + random() * 3.6);
      out
        .copy(velocity)
        .setLength(random() * POMEGRANATE.r * GREAT)
        .add(object.position);
      juice.drop(
        out,
        velocity,
        seed,
        0.014 + random() * 0.014,
        i % 29 === 0 ? 0.05 + random() * 0.08 : 0,
        0.6 + random() * 0.5,
      );
    }
    // A wave over the whole wall.
    for (let i = 0; i < 6; i++) {
      at.copy(object.position).x += (i - 2.5) * 0.05;
      out.set((i - 2.5) * 0.5, (i % 3) * 0.35 - 0.2, 0);
      splash.paint(at, out, wines[i % 3]!, 2, 0.26, 0.6);
    }
    for (let i = 0; i < 10; i++) {
      const a = (i / 10) * Math.PI * 2;
      out.set(Math.cos(a), Math.sin(a), 0);
      splash.cut(POMEGRANATE, object.position, out, edge.set(0, 0, -1), 9, 0.45);
    }
    wet.visor(juiceTone);
    // One fruit, however often it was gashed: it counts once, and every gash is in its worth.
    kit.points.hit(1, 100 + count * 100, object.position);
    kit.arena.hit(0, 1, object.position);
    kit.effects.play("boom", 0.8, 0, 1.3);
    kit.effects.play("cutShell", 1, 0, 0.7);
    kit.effects.play("splat", 0.9, 0.18, 0.7);
    kit.effects.play("splat", 0.7, 0.34, 0.95);
    kit.buzz(0, "crunch", 1);
    kit.buzz(1, "crunch", 1);
    kit.cheer();
  };

  const clear = (): void => {
    object.visible = false;
    for (const mark of marks) mark.w = 0;
    for (const hand of last) hand.time = -9;
    count = shake = pour = 0;
    done = false;
  };

  return {
    object,
    clear,
    begin(place, next, start, finish) {
      clear();
      song = next;
      from = start;
      end = finish;
      home.set(place.spot.x, place.eye - BELOW, place.head.z - AHEAD);
    },
    hurry(start, finish) {
      from = Math.min(from, start);
      end = Math.min(end, finish);
    },
    update(frame, dt, time) {
      clock = time;
      if (done || time < from) return;
      if (time >= end) {
        if (object.visible) burst();
        return;
      }
      if (!object.visible) {
        object.visible = true;
        kit.effects.play("swell", 0.6);
      }
      const up = Math.min(1, (time - from) / RISE);
      const eased = 1 - (1 - up) ** 3;
      const ripe = Math.min(1, count / 14);
      shake *= Math.exp(-dt * 6);
      const tremble = 0.006 + 0.018 * ripe + 0.024 * shake;
      object.position.copy(home);
      // Up out of the boards.
      object.position.y += (eased - 1) * (home.y + size.y + 0.1) + 0.018 * Math.sin(time * 2.2);
      object.position.x += tremble * Math.sin(time * 47);
      object.position.y += tremble * Math.sin(time * 59);
      object.rotation.set(
        0.18,
        Math.sin(time * 0.8) * 0.45,
        0.08 + tremble * 3 * Math.sin(time * 37),
      );
      object.scale.setScalar(GREAT * (0.7 + 0.3 * eased) * (1 + ripe * 0.14 + 0.06 * shake));
      object.updateMatrixWorld();
      material.uniforms.ripe!.value = ripe * ripe;
      for (let h = 0; h < 2; h++) {
        const sword = kit.swords.list[h]!;
        const cut = sweep(sword, object.position, object.quaternion, size, 1.4);
        const memory = last[h]!;
        if (!cut || up < 0.6) continue;
        // A new stroke: after a breath, or turned round.
        if (time - memory.time < AGAIN && memory.way.dot(cut.swing) > 0.3) continue;
        memory.time = time;
        memory.way.copy(cut.swing);
        gash(h, cut.normal, cut.offset, cut.swing, frame);
      }
      // Juice and seeds pour out of every opening.
      pour -= dt;
      if (count > 0 && pour <= 0) {
        pour = 0.12 / Math.min(count, 10);
        const slot = Math.floor(random() * Math.min(count, GASHES));
        const mark = marks[slot]!;
        out.set(mark.x, mark.y, mark.z).applyMatrix4(object.matrixWorld);
        velocity
          .copy(out)
          .sub(object.position)
          .normalize()
          .multiplyScalar(0.35 + random() * 0.5);
        const pip = random() < 0.3;
        juice.drop(
          out,
          velocity,
          pip ? seed : juiceTone,
          pip ? 0.008 : 0.004 + random() * 0.005,
          random() < 0.2 ? 0.045 : 0,
          pip ? 0.35 : 0,
        );
      }
    },
    targets(into, n, time) {
      if (!object.visible || done) return n;
      into[n] ??= { kind: "pomegranate", position: new Vector3(), hand: -1, angle: 0, due: 0 };
      const target = into[n]!;
      target.kind = "pomegranate";
      target.position.copy(object.position);
      target.hand = -1;
      target.due = Math.max(0, from + RISE - time);
      return n + 1;
    },
  };
}
