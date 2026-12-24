/** Watches one hand: how far the grip travels against how much it turns, over a sliding window. */

const SIZE = 256;
const WINDOW = 2;
/** Radians of turning per metre of travel above which a hand is working from the wrist. */
const LAZY = 7;
const MIN_TURN = 3;

export interface Wrist {
  /** Grip position and orientation now. */
  push(
    time: number,
    x: number,
    y: number,
    z: number,
    qx: number,
    qy: number,
    qz: number,
    qw: number,
  ): void;
  /** Metres travelled since `time`, at most the last two seconds. */
  travel(since: number): number;
  /** 0 honest arm swings, 1 the lanes are as wide as they go. It moves gradually. */
  readonly widen: number;
  reset(): void;
}

export function createWrist(): Wrist {
  const times = new Float64Array(SIZE);
  const moved = new Float64Array(SIZE);
  const turned = new Float64Array(SIZE);
  const last = new Float64Array(7);
  let head = 0;
  let count = 0;
  let distance = 0;
  let angle = 0;
  let before = Number.NaN;
  let widen = 0;
  const drop = (): void => {
    const tail = (head - count + SIZE) % SIZE;
    distance -= moved[tail]!;
    angle -= turned[tail]!;
    count--;
  };
  return {
    get widen() {
      return widen;
    },
    push(time, x, y, z, qx, qy, qz, qw) {
      const dt = time - before;
      let step = 0;
      let turn = 0;
      // A long gap is a lost controller, not a swing.
      if (dt > 0 && dt < 0.2) {
        step = Math.hypot(x - last[0]!, y - last[1]!, z - last[2]!);
        const dot = Math.abs(qx * last[3]! + qy * last[4]! + qz * last[5]! + qw * last[6]!);
        turn = 2 * Math.acos(Math.min(1, dot));
        // Below this it is tracking noise or a resting hand.
        if (step < 0.0012) step = 0;
        if (turn < 0.006) turn = 0;
      }
      before = time;
      last[0] = x;
      last[1] = y;
      last[2] = z;
      last[3] = qx;
      last[4] = qy;
      last[5] = qz;
      last[6] = qw;
      if (count === SIZE) drop();
      while (count > 0 && times[(head - count + SIZE) % SIZE]! < time - WINDOW) drop();
      times[head] = time;
      moved[head] = step;
      turned[head] = turn;
      head = (head + 1) % SIZE;
      count++;
      distance += step;
      angle += turn;
      if (dt > 0 && dt < 0.2) {
        if (angle > MIN_TURN && angle / Math.max(0.05, distance) > LAZY)
          widen = Math.min(1, widen + dt * 0.14);
        else if (distance > 0.7) widen = Math.max(0, widen - dt * 0.05);
      }
    },
    travel(since) {
      let sum = 0;
      for (let i = 1; i <= count; i++) {
        const at = (head - i + SIZE) % SIZE;
        if (times[at]! <= since) break;
        sum += moved[at]!;
      }
      return sum;
    },
    reset() {
      head = count = 0;
      distance = angle = widen = 0;
      before = Number.NaN;
    },
  };
}
