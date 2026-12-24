import { Matrix4, Quaternion, Vector3 } from "three";
import type { Frame } from "../../contracts";

/** A scripted right controller: where the fist is and where the handle points, over time. */
type Key = readonly [
  time: number,
  x: number,
  y: number,
  z: number,
  ax: number,
  ay: number,
  az: number,
];

export const STILL: Key = [0, 0.2, 1.08, -0.4, -0.25, 0.75, -0.6];

/** Back over the shoulder, then through towards the target; `power` 0 to 1 decides how hard. */
export function swingKeys(power: number): Key[] {
  const quick = 0.3 - power * 0.15;
  const back = 0.55 + power * 0.45;
  return [
    STILL,
    [0.45, 0.2 + 0.1 * back, 1.08 + 0.2 * back, -0.4 + 0.24 * back, -0.1, 0.55, 0.8 * back],
    [0.45 + quick, 0.05, 1.04 - 0.03 * power, -0.5 - 0.09 * power, -0.08, -0.1 - 0.1 * power, -1],
    [1.6, 0.08, 1.0, -0.53, -0.08, -0.22, -1],
  ];
}

export function createHandScript() {
  const position = new Vector3();
  const axis = new Vector3();
  const turn = new Quaternion();
  const one = new Vector3(1, 1, 1);
  const forward = new Vector3(0, 0, -1);
  const hand = (squeeze: number) => ({
    active: true,
    kind: "controller" as const,
    grip: new Matrix4(),
    ray: new Matrix4(),
    tip: new Vector3(),
    previousTip: new Vector3(),
    squeeze,
    grab: squeeze,
    primary: false,
    secondary: false,
    stick: { x: 0, y: 0 },
    stickDown: false,
    pulses: [] as Array<[number, number]>,
    haptic(strength: number, ms: number) {
      this.pulses.push([strength, ms]);
    },
  });
  const left = hand(0);
  left.active = false;
  const right = hand(0);
  const frame: Frame = {
    time: 0,
    dt: 1 / 72,
    away: 0,
    head: { position: new Vector3(0, 1.22, 0.02), quaternion: new Quaternion() },
    hands: [left, right],
  };

  function pose(x: number, y: number, z: number, ax: number, ay: number, az: number): void {
    position.set(x, y, z);
    axis.set(ax, ay, az).normalize();
    turn.setFromUnitVectors(forward, axis);
    right.grip.compose(position, turn, one);
    right.ray.copy(right.grip);
    right.previousTip.copy(right.tip);
    right.tip.copy(position);
  }

  return {
    frame,
    right,
    pose,
    /** Where the keys say the hand is at `t` seconds, eased between them. */
    follow(keys: readonly Key[], t: number): void {
      let i = 0;
      while (i < keys.length - 2 && t > keys[i + 1]![0]) i++;
      const a = keys[i]!,
        b = keys[i + 1]!;
      const u = b[0] > a[0] ? Math.min(1, Math.max(0, (t - a[0]) / (b[0] - a[0]))) : 1;
      const k = u * u * (3 - 2 * u);
      pose(
        a[1] + (b[1] - a[1]) * k,
        a[2] + (b[2] - a[2]) * k,
        a[3] + (b[3] - a[3]) * k,
        a[4] + (b[4] - a[4]) * k,
        a[5] + (b[5] - a[5]) * k,
        a[6] + (b[6] - a[6]) * k,
      );
    },
  };
}
