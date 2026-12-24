import type { Limits, MediaKind, MediaSpec } from "./protocol";

export function check(condition: unknown, problem: string): asserts condition {
  if (!condition) throw new Error(problem);
}
export const isObject = (v: unknown): v is Record<string, unknown> =>
  typeof v === "object" && v !== null && !Array.isArray(v);
export const inRange = (v: unknown, min: number, max: number): v is number =>
  typeof v === "number" && v >= min && v <= max;
export const isId = (v: unknown): v is number => Number.isSafeInteger(v) && (v as number) >= 0;

const list = (v: unknown, max: number): v is unknown[] => Array.isArray(v) && v.length <= max;

/**
 * The description of a text, code sheet, picture or lifted line, as it came from the sandbox.
 * `code` answers how many lines a registered code sheet has.
 */
export function mediaSpec(
  kind: MediaKind,
  raw: unknown,
  limits: Limits,
  pictures: ReadonlySet<string>,
  code: (id: number) => number | undefined,
): MediaSpec {
  check(isObject(raw), `bad ${kind}`);
  if (kind === "text") {
    const { text, size, color, width, weight, sentence } = raw;
    check(
      typeof text === "string" && text.length > 0 && text.length <= limits.textChars,
      `text is longer than ${limits.textChars} characters`,
    );
    check(inRange(size, 0.016, 0.08), "text size must be between 0.016 and 0.08 m");
    check(Number.isInteger(color) && inRange(color, 0, 0xffffff), "text: bad colour");
    check(width === 0 || inRange(width, 0.1, 0.9), "text width must be between 0.1 and 0.9 m");
    check((weight === 600 || weight === 800) && typeof sentence === "boolean", "text: bad weight");
    return { text, size, color: color as number, width: width as number, weight, sentence };
  }
  if (kind === "code") {
    const { lines, language, highlight, removed, added, width } = raw;
    check(
      list(lines, limits.codeLines) &&
        lines.length > 0 &&
        lines.every((l) => typeof l === "string" && l.length <= limits.codeLineChars),
      `code takes 1 to ${limits.codeLines} lines of at most ${limits.codeLineChars} characters`,
    );
    const marks = (v: unknown): number[] => {
      check(
        list(v, 100) && v.every((n) => Number.isInteger(n) && inRange(n, 1, lines.length)),
        "code: a marked line does not exist",
      );
      return v as number[];
    };
    check(typeof language === "string" && language.length <= 20, "code: bad language");
    check(width === 0 || inRange(width, 0.2, 0.8), "code width must be between 0.2 and 0.8 m");
    return {
      lines: lines as string[],
      language,
      highlight: marks(highlight),
      removed: marks(removed),
      added: marks(added),
      width: width as number,
    };
  }
  if (kind === "picture") {
    const { name, width, crop } = raw;
    check(
      typeof name === "string" && pictures.has(name),
      `there is no picture "${String(name).slice(0, 60)}"`,
    );
    check(width === 0 || inRange(width, 0.1, 0.8), "picture width must be between 0.1 and 0.8 m");
    check(
      list(crop, 4) && crop.length === 4 && crop.every((v) => inRange(v, 0, 1)),
      "picture: bad crop",
    );
    const [x, y, w, h] = crop as [number, number, number, number];
    check(
      w > 0.02 && h > 0.02 && x + w <= 1.001 && y + h <= 1.001,
      "picture: crop is outside the picture",
    );
    return { name, width: width as number, crop: [x, y, w, h] };
  }
  const { of, line } = raw;
  const lines = isId(of) ? code(of) : undefined;
  check(
    lines !== undefined && Number.isInteger(line) && inRange(line, 1, lines),
    "lift: there is no such line",
  );
  return { of: of as number, line: line as number };
}
