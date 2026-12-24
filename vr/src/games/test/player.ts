// A synthetic person: honest arm swings, a cheat who only turns the wrists, and a body that ducks and steps.
import { Matrix4, Quaternion, Vector3 } from "three";
import type { Frame, Hand } from "../../contracts";
import { DEFAULT_TILT } from "../blade";
import type { Target } from "../index";

export type Style = "arm" | "wrist" | "still";

export interface Player {
  frame: Frame;
  /** Both hands up, to start a round or take the patch. */
  raised: boolean;
  update(time: number, dt: number, targets: Target[], count: number): void;
}

const ONE = new Vector3(1, 1, 1);
const FORWARD = new Vector3(0, 0, -1);
const X = new Vector3(1, 0, 0);
/** The fist's handle stands above the blade by the default tilt, and the pointing ray 45 degrees under it. */
const GRIP = new Quaternion().setFromAxisAngle(X, (DEFAULT_TILT * Math.PI) / 180);
const RAY = new Quaternion().setFromAxisAngle(X, -Math.PI / 4);
/** Human limits: metres a hand moves in a second, radians a blade turns, shoulder to fist. */
const HAND = 6;
const WRIST = 25;
const ARM = 0.66;
/** Seconds of a swing before the cut and after it. */
const SWING = 0.13;

export function createPlayer(style: Style, eye: number): Player {
  const hands = [0, 1].map(
    (): Hand => ({
      active: true,
      kind: "controller",
      grip: new Matrix4(),
      ray: new Matrix4(),
      tip: new Vector3(),
      previousTip: new Vector3(),
      squeeze: 0,
      grab: 0,
      primary: false,
      secondary: false,
      stick: { x: 0, y: 0 },
      stickDown: false,
      haptic: () => {},
    }),
  ) as [Hand, Hand];
  const frame: Frame = {
    time: 0,
    dt: 0,
    head: { position: new Vector3(0, eye, 0), quaternion: new Quaternion() },
    hands,
    away: 0,
  };
  const at = [new Vector3(-0.25, eye - 0.55, -0.25), new Vector3(0.25, eye - 0.55, -0.25)];
  const aim = [new Vector3(0, 0.4, -1).normalize(), new Vector3(0, 0.4, -1).normalize()];
  const goal = new Vector3();
  const way = new Vector3();
  const swing = new Vector3();
  const shoulder = new Vector3();
  const turn = new Quaternion();
  const flip = [1, 1];
  const last: Array<Target | undefined> = [undefined, undefined];
  let dip = 0;
  let stepped = 0;
  let aside = 0;
  const middle = new Vector3();
  const home = new Vector3();
  const across = new Vector3();

  /**
   * A whole-arm stroke through the cube in its arrow's direction: the blade starts laid back, the fist
   * travels with it, and both are through `SWING` seconds after the beat.
   */
  const stroke = (side: number, next: Target, targets: Target[], count: number): void => {
    let n = 0;
    middle.set(0, 0, 0);
    for (let i = 0; i < count; i++) {
      const t = targets[i]!;
      if (t.kind !== "cube" || t.hand !== next.hand || Math.abs(t.due - next.due) > 0.02) continue;
      middle.add(t.position);
      n++;
    }
    middle.divideScalar(n);
    const u = Math.max(-SWING, Math.min(SWING, -next.due));
    swing.set(Math.sin(next.angle), -Math.cos(next.angle), 0);
    home
      .copy(middle)
      .add(across.set(-side * 0.04, -0.06, 0.6))
      .sub(shoulder);
    home.clampLength(0, ARM).add(shoulder);
    way.copy(middle).sub(home).normalize();
    across.copy(swing).addScaledVector(way, -swing.dot(way)).normalize();
    const lean = Math.max(-1.15, Math.min(0.95, u * 9.5));
    way.multiplyScalar(Math.cos(lean)).addScaledVector(across, Math.sin(lean)).normalize();
    goal.copy(home).addScaledVector(swing, Math.max(-0.3, Math.min(0.3, u * 2.6)));
    goal.sub(shoulder).clampLength(0, ARM).add(shoulder);
  };
  const reach = 0.45;

  const radial = new Vector3();
  const right = new Vector3();
  const up = new Vector3();
  const UP = new Vector3(0, 1, 0);

  /** A whole-arm sweep through something that is anywhere around the body, along `angle`. */
  const slash = (middle: Vector3, angle: number, due: number): void => {
    radial.copy(middle).sub(shoulder);
    const far = radial.length();
    radial.divideScalar(far);
    right.crossVectors(radial, UP).normalize();
    up.crossVectors(right, radial);
    swing.copy(right).multiplyScalar(Math.sin(angle)).addScaledVector(up, -Math.cos(angle));
    const u = Math.max(-SWING, Math.min(SWING, -due));
    const lean = Math.max(-1.15, Math.min(0.95, u * 9.5));
    way
      .copy(radial)
      .multiplyScalar(Math.cos(lean))
      .addScaledVector(swing, Math.sin(lean))
      .normalize();
    goal
      .copy(shoulder)
      .addScaledVector(radial, Math.max(0.12, Math.min(ARM, far - 0.45)))
      .addScaledVector(swing, Math.max(-0.28, Math.min(0.28, u * 2.4)));
  };

  /** Moves a hand no faster than a person does, and turns the blade no faster than a wrist does. */
  const drive = (s: number, dt: number): void => {
    at[s]!.add(goal.sub(at[s]!).clampLength(0, HAND * dt));
    const turning = aim[s]!.angleTo(way);
    aim[s]!.lerp(way, turning > WRIST * dt ? (WRIST * dt) / turning : 1).normalize();
  };

  const place = (s: number): void => {
    turn.setFromUnitVectors(FORWARD, aim[s]!);
    hands[s]!.grip.compose(at[s]!, turn.multiply(GRIP), ONE);
    hands[s]!.ray.compose(at[s]!, turn.multiply(RAY), ONE);
    hands[s]!.previousTip.copy(hands[s]!.tip);
    hands[s]!.tip.copy(at[s]!);
  };

  const player: Player = {
    frame,
    raised: false,
    update(time, dt, targets, count) {
      frame.time = time;
      frame.dt = dt;
      let wall: Target | undefined;
      let spread = 0;
      let cubes = 0;
      for (let i = 0; i < count; i++) {
        const t = targets[i]!;
        if (t.kind === "wall" && t.due < 0.55 && t.due + t.hold! > -0.05) wall ??= t;
        if (t.kind === "cube" && t.due < 1.2 && t.due > -0.1) {
          spread += t.position.x;
          cubes++;
        }
      }
      const moving = style !== "still";
      const low = wall ? eye - wall.position.y : 0;
      dip += ((moving ? low : 0) - dip) * Math.min(1, dt * 9);
      // A figure that stands to one side is followed by a step; a wall is stepped away from.
      const mean = cubes ? spread / cubes : 0;
      if (Math.abs(mean) > 0.3) aside = Math.sign(mean) * 0.36;
      else if (cubes && Math.abs(mean) < 0.12) aside = 0;
      const stand = !moving ? 0 : wall ? wall.position.x : aside;
      stepped += Math.max(-1.6 * dt, Math.min(1.6 * dt, stand - stepped));
      frame.head.position.set(stepped, eye - dip, 0);
      for (let s = 0; s < 2; s++) {
        const side = s === 0 ? -1 : 1;
        shoulder.set(stepped + side * 0.18, frame.head.position.y - 0.24, 0.02);
        let next: Target | undefined;
        for (let i = 0; i < count; i++) {
          const t = targets[i]!;
          if (t.kind === "wall" || t.kind === "bomb") continue;
          const mine =
            t.hand === s || (t.hand === -1 && (s === 0 ? t.position.x < 0 : t.position.x >= 0));
          const past = t.kind === "cube" ? -0.08 : -0.14;
          // Bells are reached for only when they are about there.
          const early = t.kind === "bell" ? 0.25 : 0.55;
          if (mine && t.due > past && t.due < early && (!next || t.due < next.due)) next = t;
        }
        goal.copy(shoulder).add(way.set(side * 0.08, -0.3, -0.26));
        way.set(side * 0.1, 0.45, -1).normalize();
        if (player.raised) {
          goal.copy(shoulder).add(swing.set(side * 0.06, 0.55, -0.08));
          way.set(0, 1, -0.2).normalize();
        } else if (next?.kind === "cube" && style === "arm") {
          stroke(side, next, targets, count);
          drive(s, dt);
          place(s);
          continue;
        } else if (next?.kind === "pomegranate" && style === "arm") {
          // Back and forth, one hand on the way down while the other comes up.
          const phase = (time * Math.PI) / 0.3 + s * (Math.PI / 2);
          slash(next.position, side * -0.4, Math.cos(phase) * SWING);
          drive(s, dt);
          place(s);
          continue;
        } else if (next?.kind === "bell" && style !== "still") {
          goal.copy(next.position).sub(shoulder).clampLength(0, ARM).add(shoulder);
          drive(s, dt);
          place(s);
          continue;
        } else if (next?.kind === "fruit" && style === "arm") {
          // A fan is one stroke: aim at the middle of those this hand takes at the same moment.
          let n = 0;
          middle.set(0, 0, 0);
          for (let i = 0; i < count; i++) {
            const t = targets[i]!;
            if (t.kind !== "fruit" || t.hand !== next.hand || t.angle !== next.angle) continue;
            if (Math.abs(t.due - next.due) > 0.16) continue;
            middle.add(t.position);
            n++;
          }
          slash(middle.divideScalar(n), next.angle, next.due);
          drive(s, dt);
          place(s);
          continue;
        } else if (next && style !== "still") {
          if (next !== last[s]) flip[s] = -flip[s]!;
          last[s] = next;
          const angle = next.hand === -1 ? (flip[s]! > 0 ? 0 : Math.PI) : next.angle;
          swing.set(Math.sin(angle), -Math.cos(angle), 0);
          const u = Math.max(-1, Math.min(1, -next.due / 0.11));
          if (style === "arm") {
            way
              .set(side * -0.05, 0.05, -1)
              .addScaledVector(swing, u * 0.45)
              .normalize();
            goal
              .copy(next.position)
              .addScaledVector(way, -reach)
              .addScaledVector(swing, u * 0.2);
            // An arm can only reach so far from its shoulder.
            goal.sub(shoulder).clampLength(0, 0.64).add(shoulder);
          } else {
            way
              .copy(next.position)
              .addScaledVector(swing, u * 0.2)
              .sub(goal)
              .normalize();
            // A wrist with the forearm held still turns about fifty degrees each way.
            const off = way.angleTo(FORWARD);
            if (off > 0.87) way.lerp(FORWARD, 1 - 0.87 / off).normalize();
          }
        }
        const speed = next && next.due < 0.14 ? 38 : 11;
        at[s]!.lerp(goal, Math.min(1, dt * speed));
        aim[s]!.lerp(way, Math.min(1, dt * speed)).normalize();
        place(s);
      }
    },
  };
  return player;
}
