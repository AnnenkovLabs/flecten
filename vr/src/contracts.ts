import type { Box3, Camera, Group, Matrix4, Object3D, Quaternion, Raycaster, Vector3 } from "three";

/** Everything a module may rely on from another. Change it only together with every module that uses it. */

export interface Frame {
  /** Seconds since start and since the previous frame. */
  time: number;
  dt: number;
  head: { position: Vector3; quaternion: Quaternion };
  hands: readonly [Hand, Hand];
  /** 0 at the table, 1 out in the night of a round. */
  away: number;
}

/** Left is 0, right is 1. A controller, or a tracked bare hand. */
export interface Hand {
  active: boolean;
  kind: "controller" | "hand";
  /** World matrices of the grip and of the pointing ray. */
  grip: Matrix4;
  ray: Matrix4;
  /** The point that touches things: controller tip or index fingertip, and where it was a frame ago. */
  tip: Vector3;
  previousTip: Vector3;
  /** Trigger or pinch, 0 to 1. */
  squeeze: number;
  /** Taking hold of a thing: the grip button, the trigger or a pinch, 0 to 1. */
  grab: number;
  primary: boolean;
  secondary: boolean;
  /** The thumbstick, x to the right and y towards the person, each -1 to 1; zero on a bare hand. */
  stick: { x: number; y: number };
  stickDown: boolean;
  haptic(strength: number, ms: number): void;
}

/** Something a hand can poke, or point at and squeeze. */
export interface Touchable {
  object: Object3D;
  /**
   * Its buttons as boxes in the object's own space, the front towards +z. The laser is drawn to them
   * and they light up. Without it the whole object is one button.
   */
  spots?(): readonly Box3[];
  /** How near a laser is drawn to a button, degrees. */
  snap?: number;
  /** For a thing that finds its own hit: metres along the ray. It is pointed at, never poked. */
  cast?(ray: Raycaster): number | undefined;
  /**
   * The floor: it has a laser only when nothing else takes it, not even by drawing it to a button.
   * `ray.far` is how far it can see.
   */
  ground?: boolean;
  /** Poked directly or by ray. `held` counts seconds while contact lasts. */
  press?(hand: Hand, at: Vector3, byRay?: boolean): void;
  hold?(hand: Hand, held: number): void;
  release?(hand: Hand): void;
  hover?(hand: Hand | undefined): void;
}
export interface Touch {
  add(item: Touchable): () => void;
  update(frame: Frame): void;
  /** The ray of the press being handled. */
  raycaster: Raycaster;
  /** The lasers and the lit buttons; the host adds it to the scene. */
  object: Object3D;
}

export type Mood =
  "idle" | "listening" | "thinking" | "working" | "waiting" | "showing" | "resting";

export interface Mate {
  root: Group;
  setMood(mood: Mood): void;
  /** One-off gestures over the current mood. */
  play(gesture: "wave" | "nod" | "hop" | "wince" | "shrug" | "present"): void;
  /** Loudness of its own voice, 0 to 1, drives the mouth. */
  speaking(level: number): void;
  /** Loudness of the person's voice. */
  hearing(level: number): void;
  /** Stands on the table while the person holds the whip: its back to them, or as they last turned it. */
  turnBack(on: boolean): void;
  /** Takes hold of it there with the free hand and turns it. */
  readonly turnable: Touchable;
  /** The soft behind as live world-space spheres, for things that drape over it or bounce off it. */
  readonly cushions: ReadonlyArray<{ center: Vector3; radius: number }>;
  /** A blow in world space, metres and metres per second. True when it landed on the soft behind, which then springs. */
  swat(at: Vector3, velocity: Vector3): boolean;
  /** Out in the night of a round: stands at `at` and dances to the song's `beat`; undefined puts it back. */
  dance(at: Vector3 | undefined, beat: number): void;
  /** Throws its arms up for a moment. */
  cheer(): void;
  /** What it looks at besides the person: the laptop, a scene, a card. */
  lookAt(target: Vector3 | undefined): void;
  /** Where its voice comes from. */
  mouth: Object3D;
}

export interface Room {
  scene: Object3D;
  /** On the table top, centre, +z towards the person. */
  stageAnchor: Group;
  table: Group;
  mate: Mate;
  /** Things in the room that answer a hand: the snow globe on the table and the sleeping cat. */
  touchables: Touchable[];
  /** Hidden things to find in the room; the listener hears each one every time it is triggered. */
  secrets: readonly string[];
  onSecret(listener: (id: string) => void): () => void;
  setState(state: {
    working: boolean;
    subagents: ReadonlyArray<{ id: string; name: string }>;
  }): void;
  ember(): void;
  celebrate(): void;
  shadowDirty(): void;
  update(frame: Frame): void;
  ready: Promise<void>;
}

/** The person's and the teammate's voices. */
export interface Voice {
  start(context: AudioContext, stream: MediaStream | undefined): Promise<void>;
  /**
   * Resolves when the sentence has been spoken, or at once when `signal` aborts. Sentences queue.
   * `written`: it already stands on the table, so without a voice it needs no caption.
   */
  say(
    text: string,
    options?: { signal?: AbortSignal; language?: string; written?: boolean },
  ): Promise<void>;
  hush(): void;
  mute(muted: boolean): void;
  on(listener: (event: VoiceEvent) => void): () => void;
  readonly speaking: boolean;
  update(): void;
}
export type VoiceEvent =
  | { type: "speech.started" }
  | { type: "level"; person: number; mate: number }
  | { type: "speech.ended" }
  /** `chat` is the one that was open while it was said; recognition can take longer than a switch. */
  | { type: "heard"; text: string; language?: string; chat?: string }
  | { type: "failed"; error: string };

/** Real things from the work that a scene may show, by the name its author uses. */
export interface Materials {
  /** Screenshots and other pictures as same-origin or data URLs. */
  pictures: Readonly<Record<string, string>>;
}

/** What the agent shows on the table while it explains. */
export interface Stage {
  /** Resolves when the play is over, or with the error the author must fix. */
  play(
    code: string,
    materials: Materials,
    signal?: AbortSignal,
  ): Promise<{ ok: true } | { ok: false; error: string }>;
  /** Pressed along this ray; with a hand, a sheet under it comes along until let go. */
  touch(raycaster: Raycaster, hand?: Hand): void;
  clear(): void;
  readonly showing: boolean;
  update(frame: Frame): void;
}
export interface StageHost {
  anchor: Group;
  say(text: string, signal: AbortSignal): Promise<void>;
  shadowDirty(): void;
  lookAt(target: Vector3 | undefined): void;
}

export interface Card {
  id: string;
  kind: "question" | "approval";
  title: string;
  /** The whole text being decided on: the command, the path, the plan. The board pages through it. */
  detail?: string;
  /** In plain words why an approval needs care. */
  risks?: ReadonlyArray<string>;
  /** Several of the plain choices may be picked, then confirmed with `done`. */
  multiple?: boolean;
  /** For approvals the harness marks as dangerous: hold to allow. */
  dangerous?: boolean;
  choices: ReadonlyArray<{ id: string; label: string; tone: "yes" | "no" | "plain" }>;
}

/** What Flecten is doing, as the room needs it. */
export type AgentEvent =
  | { type: "connection"; state: "connecting" | "online" | "offline" | "unpaired" | "empty" }
  | { type: "phase"; phase: "idle" | "talking" | "working" }
  /** A complete spoken sentence of the answer, in order. */
  | { type: "sentence"; turn: string; text: string }
  | { type: "answer"; chat: string; turn: string; question: string; text: string }
  | {
      type: "action";
      id: string;
      label: string;
      state: "running" | "done" | "failed";
      file?: string;
    }
  | { type: "tests"; passed: boolean }
  | { type: "subagents"; list: ReadonlyArray<{ id: string; name: string }> }
  | { type: "card"; card: Card }
  | { type: "card.closed"; id: string }
  /** The model, the level, the mode, the access or the context of the open chat is now another one. */
  | { type: "setup" }
  | { type: "finished"; ok: boolean };

/** What the person picked on a card, or said to it. */
export interface CardChoice {
  id?: string;
  /** The picks of a question that allows several. */
  ids?: readonly string[];
  text?: string;
}

export interface Agent {
  on(listener: (event: AgentEvent) => void): () => void;
  send(text: string, voiced: boolean): Promise<void>;
  stop(): Promise<void>;
  answer(cardId: string, choice: CardChoice): Promise<void>;
  projects(): Promise<ReadonlyArray<{ path: string; name: string }>>;
  open(path: string): Promise<void>;
  openChat(id: string | undefined): Promise<void>;
  /** Any protocol command, for modules with their own needs. */
  command<T>(type: string, fields?: Record<string, unknown>, signal?: AbortSignal): Promise<T>;
}

export interface Games {
  group: Group;
  /** Ask for the play area, then start. Resolves with the result when the round ends. */
  start(kind: "blades" | "toss" | "squats", signal: AbortSignal): Promise<RoundResult>;
  /** The world outside the round. */
  signal(
    event:
      | { type: "tests"; passed: boolean }
      | { type: "finished"; ok: boolean }
      | { type: "freeze"; frozen: boolean },
  ): void;
  readonly playing: boolean;
  /** The night is around the person and the room is not. */
  readonly outside: boolean;
  update(frame: Frame, camera: Camera): void;
}
export interface RoundResult {
  kind: "blades" | "toss" | "squats";
  completed: boolean;
  score: number;
  accuracy: number;
  seconds: number;
  /** An estimate from how far the hands and the head travelled. */
  calories: number;
}
