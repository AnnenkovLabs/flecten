import type { Object3D, Vector3 } from "three";
import type { Frame } from "../contracts";
import type { Effects } from "../sound/effects";
import type { Music } from "../sound/music";
import type { Swords } from "./blade";
import type { Fibres } from "./fibres";
import type { Buzz } from "./haptics";
import type { Impacts } from "./impacts";
import type { Song } from "./songs";

/**
 * Where and how the person plays. The world was turned so that they look along -z. `spot` and `head` follow
 * them slowly when they drift, so read them whenever something new is sent on its way.
 */
export interface Place {
  /** Floor point under the middle of the body. */
  spot: Vector3;
  head: { x: number; z: number };
  /** Eye height at the start: standing, or sitting for a seated round. */
  eye: number;
  /** Shoulder to grip with the arm stretched. */
  reach: number;
  /** Free distance around the spot. */
  room: number;
  /** On a chair: nothing below the lap, no ducking, no steps. */
  seated: boolean;
}

/** The night outside in which a round is played. It listens to the music and to what the person does. */
export interface Arena {
  object: Object3D;
  begin(song: Song): void;
  /** Something happened; it answers with light within the same frame. */
  hit(hand: number, strength: number, at: Vector3): void;
  miss(): void;
  update(frame: Frame, dt: number, at: number): void;
}

/** Points, the chain of hits and its multiplier (1, 2, 4, 8), shown beside the track. The only score there is. */
export interface Points {
  /** `quality` 0 to 1 is how well it was done, `worth` how much it can bring. */
  hit(quality: number, worth: number, at: Vector3): void;
  miss(): void;
  /** The score is written in gold while it counts double. */
  gold(on: boolean): void;
  readonly chain: number;
}

export interface Kit {
  arena: Arena;
  points: Points;
  swords: Swords;
  fibres: Fibres;
  music: Music;
  effects: Effects;
  impacts: Impacts;
  buzz(hand: number, kind: Buzz, power?: number): void;
  /** The teammate throws its arms up. */
  cheer(): void;
  /** True when the person asked for no widening. */
  gentle(): boolean;
}

/** Something in the air, as the synthetic player of the test page sees it. */
export interface Target {
  kind: "cube" | "wall" | "left" | "right" | "fruit" | "bomb" | "bell" | "pomegranate";
  position: Vector3;
  /** 0 or 1 when only that hand scores, -1 for either. */
  hand: number;
  angle: number;
  /** Seconds until it reaches the striking plane. */
  due: number;
  /** For a wall: how long it stays there; `position` is then where the head is clear of it. */
  hold?: number;
}

export interface Play {
  object: Object3D;
  /** A place of its own, shown from the start of the round until the way home, in front of the night's track. */
  stage?: Object3D;
  /** Swords out, and how long their edge is; 0 keeps the hands empty. */
  edge: number;
  begin(place: Place, song: Song, round: number): void;
  update(frame: Frame, dt: number, at: number): void;
  /** Nothing new after this song position. */
  close(at: number): void;
  /** Song position at which the round is over. */
  readonly over: number;
  wave(kind: "gold" | "coral"): void;
  targets(into: Target[]): number;
  clear(): void;
}
