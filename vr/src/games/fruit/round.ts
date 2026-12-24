// The fruit round: a veranda wall to splash, fruit thrown in composed figures from behind the snow, two
// blades through them, three special bananas, a bomb to leave alone and a pomegranate to finish.
import { Color, Group, Matrix4, Vector3 } from "three";
import type { Frame } from "../../contracts";
import { sweep } from "../cut";
import { seeded } from "../random";
import type { Song } from "../songs";
import { createJudge } from "../swing";
import type { Kit, Place, Play } from "../types";
import { createBlast } from "./blast";
import { type Body, createBodies, growOf, radiusOf } from "./bodies";
import { BOMB, BOMB_GROW, createBombs } from "./bomb";
import { createCombo } from "./combo";
import { belowOf, DRAG, FALL, heightOf, START, topOf } from "./field";
import { createJuice } from "./juice";
import { KINDS, type Kind, PINEAPPLE, WATERMELON } from "./kinds";
import { LIGHT } from "./light";
import { createMeshes } from "./meshes";
import { createPomegranate } from "./pomegranate";
import { createPowers } from "./powers";
import { createRibbons } from "./ribbons";
import { createSplash, type Splash } from "./splash";
import { createStage, type Surface } from "./stage";
import { createStains } from "./stains";
import { compose, type Throw } from "./waves";
import { createWet } from "./wet";

/** Metres beyond the skin that still count. */
const MARGIN = 0.035;
/** Slower than this a blade only rests in a fruit. */
const EDGE = 1.3;
const SLOW = 0.35;

export function createFruitRound(kit: Kit): Play {
  const stage = createStage();
  const stains = createStains();
  let splash: Splash;
  const juice = createJuice(stage, stains, (size) => splash.landed(size));
  const ribbons = createRibbons(juice);
  const spot = new Vector3();
  splash = createSplash(kit, juice, ribbons, spot);
  const bodies = createBodies(stage);
  const meshes = createMeshes();
  const bombs = createBombs();
  const wet = createWet(kit.swords, juice);
  const combo = createCombo();
  const pome = createPomegranate(kit, { juice, splash, wet });
  const judge = createJudge(kit.points);
  const object = new Group();
  object.add(meshes.object, bombs.object, pome.object, ...juice.object, ribbons.object);
  object.add(wet.object, combo.object);
  const stageGroup = new Group();
  stageGroup.add(stage.object, stains.object);
  stageGroup.visible = false;
  stage.object.visible = true;

  const random = seeded(41);
  const from = new Vector3();
  const velocity = new Vector3();
  const size = new Vector3();
  const at = new Vector3();
  const edge = new Vector3();
  const across = new Vector3();
  const drift = new Vector3();
  const matrix = new Matrix4();
  const tone = new Color();
  const eyes = new Vector3();

  let throws: Array<Throw & { launch: number }> = [];
  let next = 0;
  let song: Song;
  let place: Place;
  let clock = 0;
  /** Seconds of the round as the hands feel it: it never slows. */
  let lived = 0;
  let closing = 0;
  let burstAt = 0;
  const powers = createPowers(kit, { juice, splash });
  const blast = createBlast(kit, { bodies, juice, splash, wet });
  let slow = 0;

  const riseOf = (what: Throw): number =>
    Math.sqrt((2 * (heightOf(what, place) - belowOf(what))) / FALL);

  const launch = (what: Throw): void => {
    const turn = (what.from * Math.PI) / 180;
    const rise = riseOf(what);
    from.set(
      place.spot.x + Math.sin(turn) * START,
      belowOf(what),
      place.spot.z - Math.cos(turn) * START,
    );
    topOf(what, place, velocity)
      .sub(from)
      // What the air takes on the way is thrown in at the start.
      .multiplyScalar(DRAG / (1 - Math.exp(-DRAG * rise)))
      .setY(FALL * rise);
    const body = bodies.launch(what.kind, from, velocity, 0.7 + random() * 1.3);
    if (!body) return;
    body.fan = what.fan;
    body.hand = what.hand;
    body.angle = what.angle;
    body.bomb = what.bomb;
    body.rise = rise;
    kit.effects.play("thud", what.bomb ? 0.5 : 0.16, 0, what.bomb ? 0.45 : 0.6 + random() * 0.25);
  };

  const strike = (body: Body, hand: number): void => {
    const kind: Kind = KINDS[body.kind]!;
    const sword = kit.swords.list[hand]!;
    const whole = body.cuts === 0;
    const grow = growOf(body);
    if (body.bomb) size.setScalar(BOMB * BOMB_GROW + 0.01);
    else if (whole) {
      size.set(kind.r, kind.h, kind.r).multiplyScalar(grow).addScalar(MARGIN);
      size.x += Math.abs(kind.bend) * grow * 0.5;
    } else size.setScalar(radiusOf(body) + MARGIN);
    const cut = sweep(sword, body.at, body.turn, size, body.bomb ? 0.7 : EDGE);
    if (!cut) return;
    kit.swords.flare(hand);
    if (body.bomb) {
      if (blast.strike(body, hand, cut.swing, cut.speed, powers.doubled)) {
        combo.clear();
        powers.cool();
      }
      return;
    }
    edge.subVectors(sword.tip, sword.base).normalize();
    across.copy(cut.normal).applyQuaternion(body.turn);
    at.copy(body.at).addScaledVector(across, cut.offset);
    const doubled = powers.doubled;
    splash.cut(kind, at, cut.swing, edge, cut.speed, whole ? 1 : 0.5);
    tone.set(kind.juice);
    wet.blade(hand, tone);
    const loud = 1 + powers.heat * 0.08;
    kit.effects.play("cutAir", 0.5 * loud, 0, hand === 0 ? 0.92 : 1.08);
    kit.effects.play(
      kind.voice,
      (whole ? 0.75 : 0.5) * loud,
      0.008,
      1.22 - kind.big * 0.17 + random() * 0.08,
    );
    kit.effects.play("splat", 0.2 * loud, 0.09 + random() * 0.07, 1.3 - kind.big * 0.2);
    kit.buzz(hand, kind.big === 2 && whole ? "crunch" : "cut", 0.35 + 0.3 * kind.big);
    // A half cut again splashes, but only a whole fruit counts for score, chain and accuracy.
    let good = 0.6;
    if (whole) {
      good = judge.cut(hand, cut.miss, (90 + 30 * kind.big) * doubled, at);
      const count = combo.cut(hand, at, lived);
      // Each more in the same sweep sounds a semitone higher.
      const midi = song.melody(clock) + count - 1;
      kit.music.note(midi, 0, 0.3 + 0.25 * good);
      if (count >= 3) kit.effects.play("chain", 0.5, 0, 2 ** ((midi - 84) / 12));
      if (count === 3) {
        slow = SLOW;
        powers.warm();
      }
      if (kind.big === 2 && (body.kind === WATERMELON || body.kind === PINEAPPLE || random() < 0.4))
        wet.visor(tone);
    }
    kit.arena.hit(hand, good, at);
    if (kind.power && whole) powers.start(kind.power, at);
    drift.copy(cut.swing).multiplyScalar(Math.min(1.5, cut.speed * 0.13));
    // The plane is kept in the shape's own space, as it is drawn.
    const offset = cut.normal.dot(body.centre) + cut.offset / grow;
    const push = (6 + random() * 1.6) * radiusOf(body);
    bodies.split(body, cut.normal, offset, push, drift, eyes);
  };

  const landed = (body: Body, surface: Surface, normal: Vector3): void => {
    if (body.bomb) return;
    const kind = KINDS[body.kind]!;
    tone.set(kind.juice);
    at.copy(body.at).addScaledVector(normal, -radiusOf(body) * 0.55);
    stage.hit(at, across);
    stains.add(at, normal, surface, body.velocity, radiusOf(body) * (body.cuts ? 0.7 : 1), tone);
    splash.burst(at, tone, 6 + 4 * kind.big, 1.1, 0.03);
    splash.landed(0.1 + 0.05 * kind.big);
    if (body.cuts === 0) missed(body);
  };

  /** A whole one that nobody took. */
  const missed = (body: Body): void => {
    if (body.cuts > 0 || body.bomb || body.cool > 1) return;
    body.cool = 9;
    kit.points.miss();
    kit.arena.miss();
    kit.effects.play("soft", 0.3, 0, 0.5);
  };

  const clear = (): void => {
    bodies.clear();
    juice.clear();
    ribbons.clear();
    wet.clear();
    combo.clear();
    pome.clear();
    judge.clear();
    meshes.begin();
    meshes.end();
    bombs.begin();
    bombs.end();
    powers.clear();
    slow = 0;
  };

  return {
    object,
    stage: stageGroup,
    edge: 1.1,
    clear,
    get over() {
      return closing;
    },
    begin(found, nextSong, round) {
      place = found;
      song = nextSong;
      clear();
      stains.clear();
      spot.set(place.spot.x, 0, place.spot.z);
      stage.place(spot);
      // The last chord of the song bursts the pomegranate, five bars after it rose.
      burstAt = song.last;
      closing = burstAt + 1.8;
      const finale = burstAt - 20 * song.beat;
      pome.begin(place, song, finale, burstAt);
      throws = compose(song.sections, song.beat, round, finale - song.beat / 2)
        .map((what) => ({ ...what, launch: what.at - riseOf(what) }))
        .sort((a, b) => a.launch - b.launch);
      next = 0;
      lived = 0;
    },
    close(position) {
      if (position >= burstAt) return;
      burstAt = position;
      closing = position + 1.8;
      pome.hurry(position - 8 * song.beat, position);
    },
    wave(kind) {
      powers.start(
        kind === "gold" ? "frenzy" : "ice",
        at.set(place.spot.x, place.eye - 0.3, place.head.z - 1.2),
      );
    },
    update(frame, dt, position) {
      clock = position;
      lived += dt;
      eyes.copy(frame.head.position);
      LIGHT.time.value = (LIGHT.time.value + frame.dt) % 3600;
      for (let i = 0; i < 2; i++) {
        const sword = kit.swords.list[i]!;
        judge.push(i, edge.subVectors(sword.tip, sword.base).normalize(), sword.grip, frame.dt);
      }
      powers.update(frame, dt);
      blast.fuses(dt);
      while (next < throws.length && position >= throws[next]!.launch) {
        const what = throws[next++]!;
        // Nothing late, as after a jump, and nothing into the last moments.
        if (what.at < burstAt - 2 && position - what.launch < 0.3) launch(what);
      }
      // Nothing extra once the finale is near.
      if (clock >= 0 && clock <= burstAt - 24 * song.beat)
        powers.pour(dt, clock, song.beat, launch);
      slow = Math.max(0, slow - dt);
      // Only the things slow down; the music and the hands go on.
      const step = dt * (slow > 0 ? 0.35 : 1) * (powers.ice ? 0.4 : 1);
      bodies.move(step, landed, missed);
      if (dt > 0)
        for (const body of bodies.list) {
          if (!body.live || body.cool > 0 || body.down >= 0 || body.age < 0.12 || body.cuts > 1)
            continue;
          // The hand it was thrown for first.
          for (let i = 0; i < 2 && body.live && body.cool <= 0; i++)
            strike(body, i === 0 ? body.hand : 1 - body.hand);
        }
      pome.update(frame, dt, position);
      meshes.begin();
      bombs.begin();
      for (const body of bodies.list) {
        if (!body.live) continue;
        bodies.matrix(body, matrix);
        if (body.bomb) bombs.add(matrix);
        else meshes.add(body.kind, matrix, body.a, body.b);
      }
      meshes.end();
      bombs.end();
      juice.update(step);
      ribbons.update(step, eyes);
      stains.update(dt);
      splash.update(frame.dt);
      wet.update(frame, dt);
      combo.update(dt, eyes);
      judge.update(dt);
    },
    targets(into) {
      return pome.targets(into, bodies.targets(into), clock);
    },
  };
}
