// The night outside in which a round is played: it listens to the song and answers what the person does.
import { Group, type Vector3 } from "three";
import type { Frame } from "../../contracts";
import type { Arena } from "../types";
import { createArches } from "./arches";
import { createBeams } from "./beams";
import { createBulbs } from "./bulbs";
import { createDeck } from "./deck";
import { createFirs } from "./firs";
import { woodwork } from "./garland";
import { land, MOUND } from "./land";
import { createListener } from "./listen";
import { solid } from "./paint";
import { createShared } from "./shared";
import { createShow } from "./show";
import { createSky } from "./sky";
import { createSnow } from "./snow";
import { createTrack } from "./track";
import { createWind } from "./wind";

export interface Night extends Arena {
  /** Where the teammate stands, in the arena's own space. */
  readonly mound: Vector3;
  /** Up or away: the picture's start over and the wind comes or goes. */
  show(on: boolean): void;
  /** A question is open: everything holds still and goes quiet. */
  hold(on: boolean): void;
  /** Off while a round brings its own place: the deck, the ice track, the land and all along them are put away. */
  track(on: boolean): void;
  /** Position in the song in beats, for who dances to it. */
  readonly beat: number;
  /** Everything but swords and cubes is dark: the beat before a drop. */
  readonly black: boolean;
}

const towards = (value: number, goal: number, dt: number, seconds: number): number =>
  value + (goal - value) * (1 - Math.exp(-dt / seconds));

export function createArena(out: AudioNode, onDrop: () => void = () => {}): Night {
  const shared = createShared();
  const object = new Group();
  const firs = createFirs(shared);
  const snow = createSnow(shared);
  /** The track and everything that stands along it. */
  const lane = new Group();
  lane.add(
    createTrack(shared),
    solid(shared, woodwork()),
    solid(shared, land()),
    createBulbs(shared),
    createArches(shared),
    createBeams(shared),
  );
  const deck = createDeck(shared);
  object.add(createSky(shared), firs, lane, deck, snow.object);
  object.visible = false;
  const listener = createListener();
  const wind = createWind(out);
  let held = false;
  const show = createShow(shared);
  let missed = 0;
  let still = 1;

  return {
    object,
    mound: MOUND,
    get beat() {
      return shared.beat.value;
    },
    get black() {
      return show.black;
    },
    track(on) {
      lane.visible = deck.visible = on;
    },
    show(on) {
      object.visible = on;
      wind.set(on);
      if (on) return;
      listener.load(undefined);
      held = false;
      missed = 0;
      show.reset();
      for (const hit of shared.hits.value) hit.set(0, 0, 9, 0);
    },
    hold(on) {
      held = on;
    },
    begin(song) {
      listener.load(song);
      missed = 0;
      show.reset();
    },
    hit(hand, strength, at) {
      // The ring starts within this frame, on the side of the hand.
      shared.hits.value[hand === 0 ? 0 : 1]!.set(
        at.x,
        at.z,
        0,
        0.35 + 0.65 * Math.min(1, strength),
      );
    },
    miss() {
      missed = 1;
    },
    update(frame: Frame, dt, at) {
      const real = frame.dt;
      const heard = listener.read(at, frame.time);
      shared.time.value = (shared.time.value + real * still) % 3600;
      still = towards(still, held ? 0 : 1, real, 0.25);
      shared.beat.value = heard.beat;
      // A miss takes the lamps down for a moment, a question for as long as it is open.
      missed = Math.max(0, missed - real * 1.8);
      show.update(heard, real * still, held ? 0.3 : 1 - 0.7 * missed);
      if (heard.drop && dt > 0) {
        snow.burst();
        onDrop();
      }
      for (const hit of shared.hits.value) hit.z += real;
      snow.move(real * still, heard.speed);
    },
  };
}
