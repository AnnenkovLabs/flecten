// Round one: wrapped presents rush down the ice track and are cut open on the beat.
import { type CanvasTexture, type Color, Group, Quaternion, Vector3 } from "three";
import type { Frame } from "../contracts";
import type { Cue } from "../sound/effects";
import { createCharter, type Note, type Wall } from "./chart";
import type { Cut } from "./cut";
import { createForm } from "./level";
import { HAND_TONE, WOOL } from "./material";
import { createPresents } from "./present";
import { presentSource, SIZE } from "./present-shape";
import { createShadows } from "./shadows";
import { PHRASE, type Song } from "./songs";
import { createSparks } from "./sparks";
import { createJudge } from "./swing";
import { createSwipes, EARLY, HIT, LATE } from "./swipe";
import { ahead, FLIGHT, type Lanes, layLanes, STEADY, smooth } from "./track";
import type { Kit, Place, Play, Target } from "./types";
import { createWalls } from "./walls";
import { createWrist } from "./wrist";

const POOL = 24;
/** Seconds before the beat at which the sound of the cut is laid on it: the ear is behind the eye. */
const CUE = 0.45;

interface Present {
  note: Note | undefined;
  missed: boolean;
  cue: Cue | undefined;
  x: number;
  y: number;
  /** Golden or coral after a test run: either hand may take it. */
  bonus: boolean;
  worth: number;
  tone: Color;
  position: Vector3;
  turn: Quaternion;
}

const UP = new Vector3(0, 1, 0);
const Z = new Vector3(0, 0, 1);
/** The size of the slash of a running cube; an accent has the whole one. */
const SINGLE = 0.7;
/** Chains at which the glass notes run up. */
const CHAINS = [4, 12, 28, 50, 100];

export function createBladesRound(kit: Kit, map: CanvasTexture): Play {
  const presents = createPresents(presentSource(), map, kit);
  const sparks = createSparks();
  const walls = createWalls(kit);
  const judge = createJudge(kit.points, HIT.x);
  const swipes = createSwipes();
  /** Those a blade can take this frame. */
  const aloft: Array<Present & { note: Note }> = [];
  const form = createForm();
  const shadows = createShadows(POOL);
  const object = new Group();
  object.add(presents.object, walls.object, sparks.object, shadows.object);

  const pool: Present[] = Array.from({ length: POOL }, () => ({
    note: undefined,
    missed: false,
    cue: undefined,
    x: 0,
    y: 0,
    bonus: false,
    worth: 100,
    tone: WOOL.iris,
    position: new Vector3(),
    turn: new Quaternion(),
  }));
  const wrists = [createWrist(), createWrist()];
  const lanes: Lanes = { x: 0, spacing: 0.42, rows: [0, 0, 0], plane: 0 };
  const grip = new Vector3();
  const gripTurn = new Quaternion();
  const gripScale = new Vector3();
  const blade = new Vector3();
  const roll = new Quaternion();
  let charter: ReturnType<typeof createCharter>;
  let notes: Note[] = [];
  let pending: Wall[] = [];
  let phrase = 0;
  let next = 0;
  let song: Song;
  let place: Place;
  let closing = 0;
  let clock = 0;
  let gold = 0;
  let coral = 0;
  let chained = 0;

  const spawn = (note: Note): void => {
    const it = pool.find((p) => !p.note);
    if (!it) return;
    it.note = note;
    it.missed = false;
    it.x = lanes.x + (note.col - 1.5) * lanes.spacing;
    it.y = lanes.rows[note.row]!;
    const bonus = gold > 0 ? WOOL.gold : coral > 0 ? WOOL.coral : undefined;
    if (gold > 0) gold--;
    else if (coral > 0) coral--;
    it.bonus = bonus !== undefined;
    it.worth = bonus === WOOL.gold ? 200 : 100;
    it.tone = bonus ?? HAND_TONE[note.hand]!;
  };

  const struck = (it: Present, hand: number, cut: Cut, right: boolean, eyes: Vector3): void => {
    const note = it.note!;
    const cue = it.cue;
    it.note = it.cue = undefined;
    kit.swords.flare(hand);
    presents.split(
      it.position,
      it.turn,
      it.tone,
      cut.normal,
      // The hit box is much bigger than the cube: keep the plane inside it.
      Math.max(-0.07, Math.min(0.07, cut.offset)),
      cut.swing,
      cut.speed,
      lanes.x,
    );
    form.judge(right);
    if (!right) {
      cue?.stop();
      sparks.cut(it.position, cut.swing, eyes, it.tone, 14, SINGLE);
      kit.points.miss();
      kit.arena.miss();
      kit.effects.play("thud", 0.6);
      kit.buzz(hand, "miss");
      return;
    }
    const good = judge.cut(hand, cut.miss, it.worth, it.position);
    // Both arms or a stack land heavy; a running cube stays light and crisp.
    const heavy = note.accent;
    const amount = it.bonus ? 56 : heavy ? 40 + 16 * good : 16 + 12 * good;
    sparks.cut(it.position, cut.swing, eyes, it.tone, amount, heavy || it.bonus ? 1 : SINGLE);
    kit.arena.hit(hand, heavy ? good : good * 0.45, it.position);
    cue?.level(heavy ? 0.85 + 0.4 * good : 0.45 + 0.3 * good);
    kit.buzz(hand, heavy ? "heavy" : "cut", good);
  };

  /** Before the cut the sound is as loud as the swing is fast, so it is there when the blade is. */
  const listen = (it: Present, note: Note, due: number): void => {
    const when = kit.music.clock(note.at);
    if (when === undefined || it.missed) {
      it.cue?.stop();
      it.cue = undefined;
      return;
    }
    if (due > CUE) return;
    it.cue ??= kit.effects.cue(when, note.hand === 0 ? 0.94 : 1.06);
    const { list } = kit.swords;
    const speed = it.bonus ? Math.max(list[0].speed, list[1].speed) : list[note.hand]!.speed;
    const loud = note.accent ? 0.95 : 0.55;
    it.cue.level(due < EARLY ? loud * smooth((speed - 2) / 5) : 0);
  };

  /** Flies it to where it is this frame. */
  const fly = (it: Present, at: number, head: Vector3): void => {
    const note = it.note!;
    const due = note.at - at;
    const rush = Math.max(0, Math.min(1, (due - STEADY) / (FLIGHT - STEADY)));
    const side = it.x < lanes.x ? -1 : 1;
    // Up out of the track and into its lane, spinning round into its direction.
    it.position.set(
      it.x * (1 - 0.3 * rush) + lanes.x * 0.3 * rush,
      it.y - 0.7 * rush * rush,
      lanes.plane - ahead(due),
    );
    const facing = Math.atan2(head.x - it.position.x, head.z - it.position.z);
    // The whole cube stands the way its arrow points, a diagonal one on its corner; a dot stands square.
    roll.setFromAxisAngle(Z, (note.dot ? 0 : note.angle) - rush * 2.6 * side);
    it.turn.setFromAxisAngle(UP, facing * 0.6 + side * rush * 1.4).multiply(roll);
  };

  /** What no blade took: its sound, its miss and its picture. */
  const settle = (it: Present, at: number, head: Vector3): void => {
    const note = it.note!;
    const due = note.at - at;
    listen(it, note, due);
    if (due < -LATE && !it.missed) {
      // It flies on past; only the light and a dull sound tell.
      it.missed = true;
      form.judge(false);
      kit.points.miss();
      kit.arena.miss();
      kit.effects.play("thud", 0.3);
      kit.buzz(note.hand, "miss");
    }
    const gone = it.position.z - head.z;
    const scale = smooth((FLIGHT - due) / 0.1) * (1 - smooth((gone + 0.1) / 0.5));
    if (gone > 0.4) {
      it.note = undefined;
      return;
    }
    presents.add(it.position, it.turn, scale, it.tone, note.dot, it.missed);
    if (!it.missed) shadows.add(it.position, SIZE * 0.9 * scale, it.tone);
  };

  const clear = (): void => {
    for (const it of pool) {
      it.cue?.stop();
      it.note = it.cue = undefined;
    }
    swipes.clear();
    presents.clear();
    walls.clear();
    sparks.clear();
    judge.clear();
    shadows.start();
    shadows.end();
  };

  return {
    object,
    edge: 1.32,
    clear,
    get over() {
      return closing + 0.6;
    },
    begin(at, next_song, round) {
      place = at;
      song = next_song;
      layLanes(lanes, place, 0);
      form.reset(place.seated || kit.gentle());
      charter = createCharter(
        song,
        round,
        place.seated ? "none" : place.room >= 0.8 ? "all" : "beams",
      );
      notes = [];
      pending = [];
      phrase = next = gold = coral = chained = 0;
      closing = song.last;
      for (const wrist of wrists) wrist.reset();
      clear();
    },
    close(at) {
      closing = Math.min(closing, at);
    },
    wave(kind) {
      if (kind === "gold") gold = 8;
      else coral = 3;
    },
    update(frame, dt, at) {
      clock = at;
      for (let i = 0; i < 2; i++) {
        const hand = frame.hands[i]!;
        const sword = kit.swords.list[i]!;
        judge.push(i, blade.subVectors(sword.tip, sword.base).normalize(), sword.grip, frame.dt);
        if (!hand.active) continue;
        hand.grip.decompose(grip, gripTurn, gripScale);
        wrists[i]!.push(
          frame.time,
          grip.x,
          grip.y,
          grip.z,
          gripTurn.x,
          gripTurn.y,
          gripTurn.z,
          gripTurn.w,
        );
      }
      // Lazy wrists push the lanes apart, so that the arms have to move.
      const widen = kit.gentle() ? 0 : Math.max(wrists[0]!.widen, wrists[1]!.widen);
      layLanes(lanes, place, widen);
      while (phrase < song.sections.length && at >= phrase * PHRASE * song.beat - FLIGHT - 0.1) {
        const part = charter(phrase++, form.next());
        notes.push(...part.notes);
        pending.push(...part.walls);
      }
      while (next < notes.length && at >= notes[next]!.at - FLIGHT) {
        const note = notes[next++]!;
        if (note.at <= closing) spawn(note);
      }
      while (pending.length && at >= pending[0]!.at - FLIGHT) {
        const wall = pending.shift()!;
        if (wall.at <= closing) walls.add(wall);
      }

      presents.start();
      shadows.start();
      const head = frame.head.position;
      aloft.length = 0;
      for (const it of pool) {
        if (!it.note) continue;
        fly(it, at, head);
        if (!it.missed) aloft.push(it as Present & { note: Note });
      }
      swipes.take(aloft, kit.swords.list, at, (it, hand, cut, right) =>
        struck(it, hand, cut, right, head),
      );
      for (const it of pool) if (it.note) settle(it, at, head);
      shadows.end();
      presents.end(dt);
      walls.update(frame, at, place, lanes);
      sparks.update(dt);
      judge.update(dt);
      const chain = kit.points.chain;
      if (chain !== chained && CHAINS.includes(chain))
        kit.effects.play("chain", 0.6, 0, 2 ** ((song.melody(at) - 84) / 12));
      chained = chain;
    },
    targets(into) {
      let n = 0;
      for (const { note, x, y, missed } of pool) {
        if (!note || missed) continue;
        into[n] ??= { kind: "cube", position: new Vector3(), hand: 0, angle: 0, due: 0 };
        const target: Target = into[n++]!;
        target.kind = "cube";
        target.position.set(x, y, lanes.plane);
        target.hand = note.hand;
        target.angle = note.angle;
        target.due = note.at - clock;
      }
      return walls.targets(into, n, clock, place, lanes);
    },
  };
}
