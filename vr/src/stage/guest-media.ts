import type * as Three from "three";
import type { GuestTime } from "./guest-time";
import type { Limits, MediaKind, MediaSpec } from "./protocol";
import type { stackLine } from "./stack-line";

export interface MediaData {
  type: MediaKind;
  spec: MediaSpec;
  /** The author's line that made it, for errors. */
  at: number;
}

// Runs inside QuickJS, shipped there with Function.prototype.toString(): reference nothing outside its own body.
export function guestMedia(
  THREE: typeof Three,
  scene: Three.Group,
  time: GuestTime,
  limits: Limits,
  pictures: string[],
  readStack: typeof stackLine,
) {
  const made: Three.Object3D[] = [];
  let steps = 0;

  const line = () => readStack(String(new Error().stack))?.line ?? 0;
  const fail = (problem: string): never => {
    throw new TypeError(problem);
  };
  const options = (given: unknown, what: string, keys: string[]): any => {
    if (given === undefined) return {};
    if (!given || typeof given !== "object") fail(`${what}: options must be an object`);
    for (const key of Object.keys(given as object)) {
      if (!keys.includes(key))
        fail(`${what}: unknown option "${key}"; options are ${keys.join(", ")}`);
    }
    return given;
  };
  const number = (v: unknown, what: string, min: number, max: number, fallback: number): number => {
    if (v === undefined) return fallback;
    if (typeof v !== "number" || !(v >= min && v <= max))
      return fail(`${what} must be a number from ${min} to ${max}, got ${String(v)}`);
    return v;
  };
  const colour = (v: unknown, what: string): number => {
    const color = new THREE.Color();
    color.r = -1;
    if (typeof v === "number") color.setHex(v);
    else if (typeof v === "string") color.set(v);
    if (color.r < 0) fail(`${what}: not a colour: ${String(v)}; use 0xf6ead6 or "#f6ead6"`);
    return color.getHex();
  };

  const make = (type: MediaKind, spec: MediaSpec, at = line()) => {
    const object = new THREE.Object3D();
    object.userData.stage = { type, spec, at } satisfies MediaData;
    made.push(object);
    return object;
  };

  const text = (what: unknown, given?: unknown, sentence = false) => {
    const o = options(given, "text()", ["size", "color", "width", "weight"]);
    const string = String(what);
    if (!string.trim()) fail("text(string) needs some text");
    if (string.length > limits.textChars)
      fail(
        `text() takes at most ${limits.textChars} characters, got ${string.length}; split it into steps`,
      );
    if (o.weight !== undefined && o.weight !== 600 && o.weight !== 800)
      fail("text(): weight is 600 or 800");
    // A value of a few characters is the result itself, so it is seen first.
    const value = !sentence && string.length <= 12;
    return make("text", {
      text: string,
      size: number(
        o.size,
        "text() size (letter height in metres)",
        0.016,
        0.08,
        sentence ? 0.025 : value ? 0.05 : 0.022,
      ),
      color: colour(o.color ?? 0xf6ead6, "text() color"),
      width: number(o.width, "text() width", 0.1, 0.9, 0),
      weight: o.weight ?? (sentence || value ? 800 : 600),
      sentence,
    });
  };

  const code = (source: unknown, given?: unknown) => {
    const o = options(given, "code()", ["language", "highlight", "removed", "added", "width"]);
    if (typeof source !== "string" || !source.trim()) fail("code(string) needs the lines of code");
    const lines = (source as string).split("\r").join("").split("\t").join("  ").split("\n");
    while (!lines[0]!.trim()) lines.shift();
    while (!lines[lines.length - 1]!.trim()) lines.pop();
    if (lines.length > limits.codeLines)
      fail(
        `code() takes at most ${limits.codeLines} lines, got ${lines.length}; show only the lines the sentence is about`,
      );
    const long = lines.findIndex((l) => l.length > limits.codeLineChars);
    if (long >= 0)
      fail(`code(): line ${long + 1} is longer than ${limits.codeLineChars} characters`);
    const numbers = (v: unknown, what: string): number[] => {
      const list = v === undefined ? [] : Array.isArray(v) ? v : [v];
      for (const n of list) {
        if (!Number.isInteger(n) || n < 1 || n > lines.length)
          fail(
            `code() ${what}: there is no line ${String(n)}; the code has lines 1 to ${lines.length}`,
          );
      }
      return list as number[];
    };
    const object = make("code", {
      lines,
      language: String(o.language ?? "ts").slice(0, 20),
      highlight: numbers(o.highlight, "highlight"),
      removed: numbers(o.removed, "removed"),
      added: numbers(o.added, "added"),
      width: number(o.width, "code() width", 0.2, 0.8, 0),
    });
    const lifted: Three.Object3D[] = [];
    (object as any).lift = (n: number) => {
      if (!Number.isInteger(n) || n < 1 || n > lines.length)
        fail(`lift(line): there is no line ${String(n)}; the code has lines 1 to ${lines.length}`);
      if (lifted[n]) return lifted[n];
      const part = make("lift", { of: object.id, line: n });
      lifted[n] = part;
      object.add(part);
      time.move(part, { to: [0, 0, 0.04], scale: 1.04 }, 0.7);
      return part;
    };
    return object;
  };

  const picture = (name: unknown, given?: unknown) => {
    const o = options(given, "picture()", ["width", "crop"]);
    if (!pictures.includes(name as string)) {
      fail(
        `there is no picture "${String(name)}"; ${pictures.length ? `the pictures are: ${pictures.map((p) => `"${p}"`).join(", ")}` : "no pictures were given"}`,
      );
    }
    const crop = o.crop ?? [0, 0, 1, 1];
    if (!Array.isArray(crop) || crop.length !== 4)
      fail("picture() crop is [left, top, width, height] as fractions from 0 to 1");
    const [x, y, w, h] = crop.map((v: unknown) => number(v, "picture() crop", 0, 1, 0));
    if (!(w > 0.02 && h > 0.02 && x + w <= 1.001 && y + h <= 1.001))
      fail(
        "picture() crop is [left, top, width, height] as fractions from 0 to 1, inside the picture",
      );
    return make("picture", {
      name: name as string,
      width: number(o.width, "picture() width", 0.1, 0.8, 0),
      crop: [x, y, w, h],
    });
  };

  const step = (sentence: unknown, ...things: any[]) => {
    if (typeof sentence !== "string" || !sentence.trim())
      fail("step(sentence, ...objects): the first argument is the sentence");
    const list = things.flat();
    for (const thing of list)
      if (!thing?.isObject3D)
        fail("step(sentence, ...objects): everything after the sentence must be an object");
    const spoken = time.say(sentence as string);
    steps++;
    const slip = text(sentence, undefined, true);
    for (const object of [slip, ...list]) {
      // Passing a thing again keeps it, with everything inside it, for this step.
      object.traverse((part: any) => {
        part.userData.step = steps;
      });
      if (!object.parent) scene.add(object);
    }
    return spoken;
  };

  return {
    text: (value: unknown, given?: unknown) => text(value, given),
    code,
    picture,
    step,
    steps: () => steps,
    /** Lines that made something which was never put on the stage. */
    unshown: () => made.filter((o) => !o.parent).map((o) => (o.userData.stage as MediaData).at),
  };
}
