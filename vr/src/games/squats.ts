// Round three: snow beams come down the track to squat under, brass bells to stretch up and ring.
import {
  CanvasTexture,
  Color,
  Group,
  Mesh,
  MeshBasicMaterial,
  PlaneGeometry,
  SRGBColorSpace,
  Vector3,
} from "three";
import type { Frame } from "../contracts";
import { t } from "../text";
import { BRASS, createBells } from "./bells";
import { createFireworks } from "./fireworks";
import { BULB, createHalos } from "./halos";
import { WOOL } from "./material";
import type { Song } from "./songs";
import { type Item, squatChart } from "./squat-chart";
import { createRaiseCounter, createSquatCounter, type SquatCounter } from "./squat-count";
import { drawTally } from "./tally";
import { ahead, FLIGHT, type Lanes, layLanes, smooth } from "./track";
import type { Kit, Place, Play } from "./types";
import { createWalls } from "./walls";

/** Things come at this share of the cubes' speed, so there is time to get down. */
const PACE = 0.6;
/** The beam's lower face as a share of the standing eye height. */
const UNDER = 0.74;
const GENTLE_UNDER = 0.8;
const WAY = new Color(0.9, 0.16, 0);
/** The walls hang their beams this far under the eyes they are given. */
const HANG = 0.23;
/** A chord a step up for every one counted. */
const STEPS = [0, 2, 4, 5, 7, 9, 11, 12, 14, 16, 17, 19, 21, 23, 24];
const SHOW = [WOOL.gold, new Color(0xf0709c), new Color(0x58c4d8), new Color(0xa6d46a)];

function hintSign() {
  const canvas = document.createElement("canvas");
  canvas.width = 512;
  canvas.height = 128;
  // CPU-backed: an accelerated canvas comes back black after a GPU reset.
  const g = canvas.getContext("2d", { willReadFrequently: true })!;
  const map = new CanvasTexture(canvas);
  map.colorSpace = SRGBColorSpace;
  const mesh = new Mesh(
    new PlaneGeometry(0.9, 0.225),
    new MeshBasicMaterial({ map, transparent: true, depthWrite: false, depthTest: false }),
  );
  mesh.renderOrder = 3;
  mesh.visible = false;
  return {
    mesh,
    write(): void {
      g.clearRect(0, 0, 512, 128);
      g.fillStyle = "rgba(34,27,42,0.86)";
      g.beginPath();
      g.roundRect(4, 14, 504, 100, 44);
      g.fill();
      g.textAlign = "center";
      g.textBaseline = "middle";
      g.fillStyle = "#f6ead6";
      g.font = "800 52px Nunito, system-ui, sans-serif";
      g.fillText(t("A little lower"), 256, 66, 460);
      map.needsUpdate = true;
    },
  };
}

export function createSquatsRound(kit: Kit, reps: () => number): Play {
  const beams = createWalls(kit);
  const sides = createWalls(kit);
  const bells = createBells(kit);
  const halos = createHalos(320);
  const fireworks = createFireworks(kit.effects);
  const hint = hintSign();
  const object = new Group();
  object.add(beams.object, sides.object, bells.object, halos.object, hint.mesh);

  const lanes: Lanes = { x: 0, spacing: 0.42, rows: [0, 0, 0], plane: 0 };
  const number = new Vector3();
  const spot = new Vector3();
  let squats: SquatCounter;
  let song: Song;
  let place: Place;
  /** The place as the beams see it, and the head as they judge it. */
  let hung: Place;
  let seen: Frame | undefined;
  let items: Item[] = [];
  let next = 0;
  let under = 0;
  let need = 0;
  let target = 10;
  let closing = 0;
  let clock = 0;
  let deepest = 0;
  let bump = 0;
  let hinted = 0;
  let done = false;
  let tone = BRASS;

  const finish = (at: number): void => {
    done = true;
    beams.clear();
    sides.clear();
    bells.clear();
    const midi = song.melody(at);
    for (let i = 0; i < 5; i++) {
      spot.set(
        number.x + [0, -2.6, 2.6, -1.4, 1.4][i]!,
        number.y + [0.9, 0.2, 0.4, 1.5, 1.3][i]!,
        number.z,
      );
      fireworks.launch(spot, SHOW[i % SHOW.length]!, 2.2, i * 0.2);
    }
    kit.effects.play("chain", 0.9, 0, 2 ** ((midi - 84) / 12));
    for (let i = 0; i < 4; i++) kit.music.note(midi + [0, 4, 7, 12][i]!, i * 0.08, 0.6);
    kit.points.hit(1, 500, number);
    kit.cheer();
    play.close(Math.ceil((at + 1) / song.beat) * song.beat);
  };

  const rep = (frame: Frame, at: number): void => {
    const count = squats.count;
    bump = 1;
    const depth = place.seated ? 1 : Math.min(1, deepest / (place.eye - under));
    deepest = 0;
    kit.points.hit(Math.max(0.4, depth), 150, number);
    const midi = song.melody(at) + STEPS[Math.min(count, STEPS.length) - 1]!;
    for (let i = 0; i < 3; i++) kit.music.note(midi + [0, 4, 7][i]!, i * 0.06, 0.55);
    kit.effects.play("chain", 0.55, 0, 2 ** ((midi - 84) / 12));
    for (let hand = 0; hand < 2; hand++) {
      // A run of light up both garlands.
      spot.set(place.spot.x + (hand === 0 ? -0.9 : 0.9), 0, place.head.z - 1.6);
      kit.arena.hit(hand, 1, spot);
      kit.buzz(hand, "hit");
    }
    spot.copy(frame.head.position).setZ(frame.head.position.z - 1.3);
    kit.fibres.burst(spot, tone === BRASS ? WOOL.gold : tone, 40, 1.6);
    if (count >= target) finish(at);
  };

  /** Seated: both arms up stands for a squat. Standing: the head alone. */
  const count = (frame: Frame, dt: number, at: number): void => {
    const head = frame.head.position.y;
    let up = 0;
    for (const hand of frame.hands) {
      if (hand.active && spot.setFromMatrixPosition(hand.grip).y > head - 0.06) up++;
    }
    deepest = Math.max(deepest, place.eye - head);
    const event = squats.step(place.seated ? up : head, dt);
    if (event === "down") {
      kit.effects.play("whoosh", 0.5);
      kit.music.note(song.melody(at) - 12, 0, 0.4);
    } else if (event === "rep") rep(frame, at);
    else if (event === "shallow" && !hinted && !place.seated) {
      hinted = 2.4;
      kit.effects.play("soft", 0.6, 0, 0.8);
    }
  };

  /** Bulbs along the underside of a beam and arrows that show the way out, readable from far down. */
  const mark = (item: Item, at: number): void => {
    const due = item.beat * song.beat - at;
    if (item.beat * song.beat > closing || due * PACE > FLIGHT) return;
    const z = lanes.plane - ahead(due * PACE) + 0.02;
    const far = place.head.z - z;
    // Gone before they could be a blot in front of the eyes.
    const show = smooth((far - 1.2) / 1.8);
    if (show <= 0) return;
    const size = 0.035 + 0.0038 * far;
    if (item.side === 0) {
      for (let i = -5; i <= 5; i++) {
        spot.set(lanes.x + i * 0.228, under - 0.03, z);
        halos.add(spot, size, WAY, show, BULB);
      }
    }
    // Down into the dark gap under a beam (the snow would swallow a light); past a half wall, two to the free side.
    for (let k = -3; k <= 3; k++) {
      if (item.side === 0) {
        spot.set(lanes.x + k * 0.13, under - 0.56 + Math.abs(k) * 0.11, z);
        halos.add(spot, size * 1.9, WAY, show, BULB);
        continue;
      }
      // Low over the dark ice, clear of the garlands.
      for (let j = 0; j < 2 && Math.abs(k) < 3; j++) {
        spot.set(
          lanes.x - item.side * (0.5 + j * 0.34 - Math.abs(k) * 0.13),
          place.eye - 0.74 + k * 0.14,
          z,
        );
        halos.add(spot, size * 1.9, WAY, show, BULB);
      }
    }
  };

  const clear = (): void => {
    beams.clear();
    sides.clear();
    bells.clear();
    fireworks.clear();
    halos.start();
    halos.end();
    hint.mesh.visible = false;
  };

  const play: Play = {
    object,
    edge: 0,
    clear,
    get over() {
      return closing + (done ? 2.4 : 0.8);
    },
    begin(at, next_song) {
      place = at;
      song = next_song;
      target = Math.round(Math.max(5, Math.min(15, reps())));
      squats = at.seated ? createRaiseCounter() : createSquatCounter(at.eye);
      under = at.eye * (kit.gentle() ? GENTLE_UNDER : UNDER);
      need = Math.max(0.26, at.eye * 0.2);
      hung = { ...at, eye: under + HANG };
      layLanes(lanes, at, 0);
      closing = song.last;
      items = squatChart(
        closing / song.beat - 2,
        at.seated,
        !kit.gentle() && !at.seated && at.room >= 0.8,
      );
      next = 0;
      deepest = bump = hinted = 0;
      done = false;
      tone = BRASS;
      clear();
      number.set(at.spot.x, at.eye + 1.05, at.spot.z - 7);
      hint.write();
      // Under the horizon, so that it does not stand in front of the next beam.
      hint.mesh.position.set(at.spot.x, at.eye - 0.66, at.spot.z - 1.7);
    },
    close(at) {
      if (at >= closing) return;
      closing = at;
      kit.music.close(at);
    },
    wave(kind) {
      tone = kind === "gold" ? WOOL.gold : WOOL.coral;
    },
    update(frame, dt, at) {
      clock = at;
      layLanes(lanes, place, 0);
      halos.start();
      if (dt > 0 && !done) count(frame, dt, at);
      while (
        !done &&
        next < items.length &&
        at * PACE >= items[next]!.beat * song.beat * PACE - FLIGHT
      ) {
        const item = items[next++]!;
        const when = item.beat * song.beat;
        if (when > closing) continue;
        if (item.kind === "bell") bells.add(when, item.side || 1);
        else
          (item.kind === "beam" ? beams : sides).add({
            beat: item.beat,
            at: when * PACE,
            length: item.length * song.beat * PACE,
            side: item.side,
          });
      }
      // Anyone who is down in an honest squat is under the beam, however deep it looks.
      seen ??= { ...frame, head: { position: new Vector3(), quaternion: frame.head.quaternion } };
      seen.head.position.copy(frame.head.position);
      if (place.eye - frame.head.position.y >= need * 0.9)
        seen.head.position.y = Math.min(seen.head.position.y, under - 0.05);
      beams.update(seen, at * PACE, hung, lanes);
      sides.update(seen, at * PACE, place, lanes);
      if (!done) for (const item of items) if (item.kind !== "bell") mark(item, at);
      const tune = 2 ** ((song.melody(at) - 84) / 12);
      bells.update(frame, at, PACE, place, halos, tone, tune);
      bump = Math.max(0, bump - dt * 1.8);
      drawTally(
        halos,
        number,
        squats.count,
        target,
        tone === BRASS ? WOOL.amber : tone,
        bump,
        frame.time,
      );
      fireworks.update(dt, halos);
      halos.end();
      hinted = Math.max(0, hinted - frame.dt);
      hint.mesh.visible = hinted > 0;
      hint.mesh.material.opacity = Math.min(1, hinted * 2);
    },
    targets(into) {
      let n = 0;
      for (const item of items) {
        if (item.kind === "bell" || done) continue;
        const length = item.length * song.beat;
        // The head stands behind the striking plane, so a wall reaches it a little later.
        const due = item.beat * song.beat - clock + 0.12;
        if (due > FLIGHT / PACE || due + length < -0.2 || item.beat * song.beat > closing) continue;
        into[n] ??= { kind: "wall", position: new Vector3(), hand: -1, angle: 0, due: 0 };
        const next_ = into[n++]!;
        next_.kind = "wall";
        next_.hand = -1;
        next_.position.set(
          lanes.x - item.side * 0.32,
          item.side ? place.eye : under - 0.08,
          place.head.z,
        );
        next_.due = due;
        next_.hold = length + 0.05;
      }
      return bells.targets(into, n, clock);
    },
  };
  return play;
}
