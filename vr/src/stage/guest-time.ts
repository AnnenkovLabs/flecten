import type * as Three from "three";
import type { Limits } from "./protocol";

export interface Change {
  to?: Three.Vector3 | number[];
  /** Degrees: a number turns around the vertical axis, a triple sets all three. */
  turn?: number | number[];
  scale?: number | number[];
  hop?: boolean | number;
  squash?: boolean;
}

// Runs inside QuickJS, shipped there with Function.prototype.toString(): reference nothing outside its own body.
export function guestTime(THREE: typeof Three, limits: Limits) {
  type Channel = "to" | "turn" | "scale";
  interface Tween {
    object: Three.Object3D;
    start: number;
    seconds: number;
    from: Partial<Record<Channel, number[]>>;
    goal: Partial<Record<Channel, number[]>>;
    hop: number;
    squash: boolean;
    resolve(): void;
  }
  let now = 0;
  let timers: { at: number; resolve(): void }[] = [];
  let tweens: Tween[] = [];
  let requests: [number, string][] = [];
  const spoken = new Map<number, () => void>();
  let lastSay = 0;
  let total = 0;

  const number = (v: unknown, what: string, min: number, max: number): number => {
    if (typeof v !== "number" || !(v >= min && v <= max))
      throw new TypeError(`${what} must be a number from ${min} to ${max}, got ${String(v)}`);
    return v;
  };
  const triple = (v: any, what: string, max: number): number[] => {
    const list = v?.isVector3 ? [v.x, v.y, v.z] : v;
    if (!Array.isArray(list) || list.length !== 3) throw new TypeError(`${what} must be [x, y, z]`);
    return list.map((n) => number(n, what, -max, max));
  };

  const wait = (seconds: number = 1) => {
    number(seconds, "wait(seconds)", 0, 60);
    return new Promise<void>((resolve) => timers.push({ at: now + seconds, resolve }));
  };

  const say = (text: string) => {
    if (typeof text !== "string" || !text.trim()) throw new TypeError("say(text) needs a sentence");
    if (text.length > limits.sayChars)
      throw new TypeError(
        `say(text) takes at most ${limits.sayChars} characters, got ${text.length}; use several sentences`,
      );
    if (++total > limits.says) throw new Error(`at most ${limits.says} sentences in one play`);
    const id = ++lastSay;
    requests.push([id, text]);
    return new Promise<void>((resolve) => spoken.set(id, resolve));
  };

  const read = (object: any, channel: Channel): number[] => {
    const v =
      channel === "to" ? object.position : channel === "turn" ? object.rotation : object.scale;
    return [v.x, v.y, v.z];
  };

  const move = (object: Three.Object3D, change: Change, seconds: number = 1) => {
    if (!object || !(object as any).isObject3D)
      throw new TypeError("move(object, change, seconds): the first argument must be an object");
    if (!change || typeof change !== "object")
      throw new TypeError(
        "move(object, change, seconds): change must be { to, turn, scale, hop, squash }",
      );
    for (const key of Object.keys(change)) {
      if (!["to", "turn", "scale", "hop", "squash"].includes(key))
        throw new TypeError(`move(): unknown key "${key}"; keys are to, turn, scale, hop, squash`);
    }
    number(seconds, "move() seconds", 0, 30);
    const goal: Tween["goal"] = {};
    if (change.to !== undefined) goal.to = triple(change.to, "move() to", limits.coordinate);
    if (change.turn !== undefined) {
      const turn =
        typeof change.turn === "number"
          ? [0, change.turn, 0]
          : triple(change.turn, "move() turn", 3600);
      goal.turn = turn.map((d) => (number(d, "move() turn", -3600, 3600) * Math.PI) / 180);
    }
    if (change.scale !== undefined) {
      const s = change.scale;
      goal.scale =
        typeof s === "number"
          ? [s, s, s].map((n) => number(n, "move() scale", 0, 100))
          : triple(s, "move() scale", 100);
    }
    const hop =
      change.hop === true ? 0.03 : change.hop ? number(change.hop, "move() hop", 0, 0.3) : 0;
    // A newer move takes over the properties it names; the older one keeps the rest.
    for (const tween of tweens) {
      if (tween.object === object)
        for (const key of Object.keys(goal) as Channel[]) delete tween.goal[key];
    }
    const from: Tween["from"] = {};
    for (const key of Object.keys(goal) as Channel[]) from[key] = read(object, key);
    // Hop and squash need the channel even when the object stays where it is.
    if (hop && !goal.to) goal.to = from.to = read(object, "to");
    if ((hop || change.squash) && !goal.scale) goal.scale = from.scale = read(object, "scale");
    return new Promise<void>((resolve) =>
      tweens.push({
        object,
        start: now,
        seconds,
        from,
        goal,
        hop,
        squash: !!change.squash,
        resolve,
      }),
    );
  };

  const apply = (tween: Tween, t: number) => {
    const eased = t < 0.5 ? 4 * t * t * t : 1 - (-2 * t + 2) ** 3 / 2;
    const at = (key: Channel) =>
      tween.goal[key]?.map((v, i) => tween.from[key]![i]! + (v - tween.from[key]![i]!) * eased);
    const position = at("to");
    const turn = at("turn");
    const scale = at("scale");
    let flat = 0;
    if (tween.hop && position) {
      const distance = Math.hypot(...tween.goal.to!.map((v, i) => v - tween.from.to![i]!));
      const wave = Math.abs(Math.sin(Math.PI * t * Math.max(1, Math.round(distance / 0.08))));
      position[1]! += tween.hop * wave;
      if (t < 1) flat = Math.max(0, 0.3 - wave) * 0.4;
    }
    if (tween.squash && t > 0.7 && t < 1) flat += Math.sin(((t - 0.7) / 0.3) * Math.PI) * 0.1;
    if (position) tween.object.position.set(position[0]!, position[1]!, position[2]!);
    if (turn) tween.object.rotation.set(turn[0]!, turn[1]!, turn[2]!);
    if (scale)
      tween.object.scale.set(
        scale[0]! * (1 + flat / 2),
        scale[1]! * (1 - flat),
        scale[2]! * (1 + flat / 2),
      );
  };

  return {
    wait,
    say,
    move,
    all: (...items: any[]) => Promise.all(items.flat()),
    /** Moves the clock: resolves what is due, so that the code behind `await` runs before the frame is read. */
    advance(time: number, said: number[]) {
      now = time;
      for (const id of said) {
        spoken.get(id)?.();
        spoken.delete(id);
      }
      for (const tween of tweens) {
        const t = tween.seconds ? Math.min(1, (now - tween.start) / tween.seconds) : 1;
        apply(tween, t);
        if (t === 1) tween.resolve();
      }
      tweens = tweens.filter((tween) => tween.seconds && now - tween.start < tween.seconds);
      const due = timers.filter((timer) => timer.at <= now);
      timers = timers.filter((timer) => timer.at > now);
      for (const timer of due) timer.resolve();
    },
    take() {
      const list = requests;
      requests = [];
      return list;
    },
    pending: () => tweens.length > 0 || timers.length > 0,
    moving: () => tweens.map((tween) => tween.object),
  };
}
export type GuestTime = ReturnType<typeof guestTime>;
