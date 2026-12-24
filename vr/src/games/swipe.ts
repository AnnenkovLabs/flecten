// Which blade takes which cube this frame, and whether the cut counts.
import { type Quaternion, Vector3 } from "three";
import type { Sword } from "./blade";
import { type Cut, sweep } from "./cut";

/**
 * Half sizes of the good cut: across the arrow, along it and in depth. Far more than the cube of 0.4 m, and
 * the box stands towards the person, where the blade arrives first.
 */
export const HIT = new Vector3(0.38, 0.27, 0.45);
/** A cube without an arrow has no across and no along. */
const ANY_WAY = new Vector3(0.38, 0.38, 0.45);
const HIT_FORWARD = 0.12;
/** The other hand has to go through the middle: brushing past costs nothing. */
const WRONG = new Vector3(0.11, 0.11, 0.14);
/** Metres a second: under this a blade only cuts, or only spoils. */
const SLOW = 0.7;
const SPOIL = 2;
/** A blade busy with its own cube this close in time spoils nothing next to it. */
const NEIGHBOUR = 0.12;
/** Seconds before and after the beat in which a cut counts. */
export const EARLY = 0.2;
export const LATE = 0.15;
/** A swing within 60 degrees of the arrow is the right way. */
const AIM = 0.5;

export interface Aloft {
  note: { at: number; hand: 0 | 1; angle: number; dot: boolean };
  /** Either hand may take it. */
  bonus: boolean;
  position: Vector3;
  /** How the cube stands, its arrow's angle included. */
  turn: Quaternion;
}

export interface Swipes {
  /**
   * `cubes` are those in the air and not yet missed. Every cube a blade takes is reported once, with the cut
   * in the cube's own space; the cut is only good until the next one.
   */
  take<T extends Aloft>(
    cubes: readonly T[],
    swords: readonly [Sword, Sword],
    at: number,
    struck: (cube: T, hand: number, cut: Cut, right: boolean) => void,
  ): void;
  clear(): void;
}

export function createSwipes(): Swipes {
  /** Song position of each hand's last right cut. */
  const last = [-9, -9];
  /** The moment each hand's nearest cube belongs to. */
  const nearest = [0, 0];
  const taken = new Set<Aloft>();
  const centre = new Vector3();

  return {
    take(cubes, swords, at, struck) {
      taken.clear();
      nearest[0] = nearest[1] = Number.POSITIVE_INFINITY;
      for (const { note } of cubes)
        if (Math.abs(note.at - at) < Math.abs(nearest[note.hand]! - at))
          nearest[note.hand] = note.at;
      for (const cube of cubes) {
        const { note, bonus, position, turn } = cube;
        const due = note.at - at;
        if (due > EARLY || due < -LATE) continue;
        // Its own hand first, so that it wins when both blades are there.
        for (let i = 0; i < 2; i++) {
          const hand = i === 0 ? note.hand : 1 - note.hand;
          const own = bonus || hand === note.hand;
          // A hand's cubes go in the order of the music: one swing does not reach on into the next.
          if (own && note.at !== nearest[note.hand]) continue;
          centre.copy(position);
          if (own) centre.z += HIT_FORWARD;
          const size = own ? (note.dot ? ANY_WAY : HIT) : WRONG;
          const cut = sweep(swords[hand]!, centre, turn, size, own ? SLOW : SPOIL);
          if (!cut) continue;
          const busy = (): boolean =>
            at - last[hand]! < NEIGHBOUR ||
            cubes.some(
              (other) =>
                !taken.has(other) &&
                other.note.hand === hand &&
                Math.abs(other.note.at - note.at) < NEIGHBOUR,
            );
          if (!own && busy()) continue;
          const flat = Math.hypot(cut.swing.x, cut.swing.y) || 1;
          const along =
            (cut.swing.x * Math.sin(note.angle) - cut.swing.y * Math.cos(note.angle)) / flat;
          const right = own && (note.dot || along >= AIM);
          if (right) last[hand] = at;
          taken.add(cube);
          struck(cube, hand, cut, right);
          break;
        }
      }
    },
    clear() {
      last[0] = last[1] = -9;
    },
  };
}
