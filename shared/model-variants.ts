import { isReasoningEffort, type ReasoningEffort } from "./reasoning-effort";

const SEPARATORS = new Set(["-", "_", " ", ":", "(", ")"]);
/** Segments that may follow the level: claude-opus-5-5-high-thinking. */
const TRAILING = new Set(["thinking", "fast"]);

export interface EffortId {
  base: string;
  effort: ReasoningEffort;
}

/** Reads a level written into a model id. A name that merely ends so (qwen-max) reads the same;
 * only `effortFamilies` decides whether it really is one. */
export function splitEffort(id: string): EffortId | undefined {
  const segments: { start: number; end: number }[] = [];
  let start = 0;
  for (let at = 0; at <= id.length; at++) {
    if (at < id.length && !SEPARATORS.has(id.charAt(at))) continue;
    if (at > start) segments.push({ start, end: at });
    start = at + 1;
  }
  const word = (index: number) => {
    const segment = segments[index];
    return segment ? id.slice(segment.start, segment.end).toLowerCase() : "";
  };
  let index = segments.length - 1;
  if (TRAILING.has(word(index))) index -= 1;
  const effort = word(index);
  const segment = segments[index];
  const previous = segments[index - 1];
  if (!segment || !previous || !isReasoningEffort(effort)) return undefined;
  const bracketed = id.slice(previous.end, segment.start).includes("(");
  const rest = id.slice(segment.end + (bracketed && id.charAt(segment.end) === ")" ? 1 : 0));
  return { base: id.slice(0, previous.end) + rest, effort };
}

/**
 * Which of one provider's ids are levels of one model, as member id to base id. A base needs two
 * levels, or to be listed itself, or to be in the catalog; a lone member that the catalog knows by
 * its full id is a model of its own (gpt-5.1-codex-max).
 */
export function effortFamilies(
  ids: readonly string[],
  inCatalog: (id: string) => boolean,
): Map<string, string> {
  const listed = new Set(ids);
  const bases = new Map<string, string[]>();
  for (const id of ids) {
    const split = splitEffort(id);
    if (split) bases.set(split.base, [...(bases.get(split.base) ?? []), id]);
  }
  const families = new Map<string, string>();
  for (const [base, members] of bases) {
    const only = members.length === 1 ? members[0] : undefined;
    if (only && (!(listed.has(base) || inCatalog(base)) || inCatalog(only))) continue;
    for (const id of members) families.set(id, base);
  }
  return families;
}
