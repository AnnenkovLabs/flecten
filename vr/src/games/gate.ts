// Before a round: a board that stays in front of the person, and the moment they raise their hands.
import { Group, Vector3 } from "three";
import type { Frame, RoundResult } from "../contracts";
import { createBoard, INK, SANS, SOFT, TONES, wrap } from "../surface";
import { t } from "../text";
import { type Point, roomAround } from "./area";
import type { Track } from "./tracks";
import type { Place } from "./types";

export interface Gate {
  object: Group;
  open(kind: RoundResult["kind"], track: Track): void;
  /** True once the person has asked to start. `tick` fires as the hold fills. */
  update(
    frame: Frame,
    outline: ReadonlyArray<Point> | undefined,
    paused: boolean,
    tick: () => void,
  ): boolean;
  /** Where and how they play. Call after the world has been turned to them. */
  place(frame: Frame, outline: ReadonlyArray<Point> | undefined): Place;
}

const HOLD = 0.7;
const FAR = 1.5;

const angle = (a: number): number => Math.atan2(Math.sin(a), Math.cos(a));

export function createGate(): Gate {
  let kind: RoundResult["kind"] = "blades";
  let track: Track | undefined;
  let small = false;
  let held = 0;
  let waited = 0;
  let eye = 0;
  let armed = false;
  let yaw: number | undefined;
  let following = false;
  const board = createBoard({
    width: 900,
    height: 470,
    paint({ g, w, h, button }) {
      button({ id: "start", x: 46, y: h - 126, w: w - 92, h: 96, tone: "amber" });
      g.textAlign = "center";
      g.textBaseline = "middle";
      const lines = (text: string, size: number, weight: number, y: number): number => {
        g.font = `${weight} ${size}px ${SANS}`;
        const rows = wrap(g, text, w - 80, 2);
        rows.forEach((row, i) => {
          g.fillText(row, w / 2, y + i * size * 1.2);
        });
        return y + rows.length * size * 1.2;
      };
      g.fillStyle = INK;
      let y = lines(t("Stand or sit where it is comfortable"), 46, 800, 58);
      g.fillStyle = SOFT;
      y = lines(t("Look where there is room"), 33, 600, y + 8);
      const note = [
        ...(kind === "squats"
          ? [t("Squat under the snow beams, ring the bells. Seated: just the bells")]
          : [t("Tilt the swords with the thumbstick")]),
        ...(small ? [t("Small space: moves stay close")] : []),
      ].join(". ");
      if (note) lines(note, 28, 600, y + 6);
      // Who made the music is said where it is about to be heard; the licence asks for it.
      if (track) {
        g.font = `600 26px ${SANS}`;
        const { title, artist, licence } = track;
        g.fillText(`♪ ${title} · ${artist} · ${licence}`, w / 2, h - 156, w - 80);
      }
      g.fillStyle = TONES.amber.ink;
      g.font = `800 36px ${SANS}`;
      g.fillText(t("Raise both hands or pull both triggers"), w / 2, h - 77, w - 130);
    },
  });
  const object = new Group();
  object.add(board.object);
  const grip = new Vector3();
  const last = new Vector3();
  const ahead = new Vector3();

  const follow = (frame: Frame): void => {
    const head = frame.head.position;
    ahead.set(0, 0, -1).applyQuaternion(frame.head.quaternion);
    const looking = Math.atan2(-ahead.x, -ahead.z);
    const first = yaw === undefined;
    let now = yaw ?? looking;
    const off = angle(looking - now);
    // It waits while the person reads it and comes after them when they turn away.
    if (Math.abs(off) > 0.35) following = true;
    else if (Math.abs(off) < 0.04) following = false;
    const k = first ? 1 : 1 - Math.exp(-frame.dt / 0.3);
    if (following) now += off * k;
    yaw = now;
    ahead.set(head.x - Math.sin(now) * FAR, head.y - 0.24, head.z - Math.cos(now) * FAR);
    board.object.position.lerp(ahead, k);
    board.object.rotation.set(0, now, 0);
    board.object.rotateX(-0.12);
  };

  return {
    object,
    open(next, music) {
      kind = next;
      track = music;
      held = waited = eye = 0;
      armed = small = following = false;
      yaw = undefined;
      board.progress("start", 0);
      board.redraw();
    },
    update(frame, outline, paused, tick) {
      const head = frame.head.position;
      follow(frame);
      const tight = kind !== "toss" && roomAround(outline, head) < 0.8;
      if (tight !== small || waited === 0) {
        small = tight;
        board.redraw();
      }
      waited += frame.dt;
      eye = eye ? eye + (head.y - eye) * (1 - Math.exp(-frame.dt / 0.4)) : head.y;
      let tracked = 0;
      let up = 0;
      let pulled = 0;
      for (const hand of frame.hands) {
        if (!hand.active) continue;
        tracked++;
        if (hand.squeeze > 0.7) pulled++;
        grip.setFromMatrixPosition(hand.grip);
        if (grip.y > head.y - 0.04) up++;
      }
      const still = head.distanceTo(last) < frame.dt * 0.12;
      last.copy(head);
      // Without controllers or tracked hands, standing still is the way to say yes.
      const free = tracked === 0;
      const asking = free ? still : up === 2 || pulled === 2;
      // Whatever was held when the board came up must be let go first.
      if (!asking || free) armed = true;
      const before = Math.floor(held * 4);
      held =
        asking && armed && !paused && waited > 0.8
          ? held + frame.dt / (free ? 3 : HOLD)
          : Math.max(0, held - frame.dt * 3);
      if (Math.floor(held * 4) > before) tick();
      board.progress("start", held);
      return held >= 1;
    },
    place(frame, outline) {
      const head = frame.head.position;
      const seated = eye < 1.37;
      return {
        spot: new Vector3(head.x, 0, head.z),
        head: { x: head.x, z: head.z },
        eye,
        // From the height: hands held up in greeting are bent and would measure half an arm.
        reach: seated ? 0.62 : Math.min(0.74, eye * 0.385),
        room: roomAround(outline, head),
        seated,
      };
    },
  };
}
