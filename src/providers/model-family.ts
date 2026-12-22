// Version numbers read from model ids, for models whose config does not state the behavior.
// ponytail: these fallbacks only apply when the catalog and the user config are silent.

const ANTHROPIC_FAMILIES = ["opus", "sonnet", "haiku", "fable", "mythos"];

export interface ModelVersion {
  major: number;
  /** Absent when the id has no minor part. */
  minor?: number;
}

/** Digits at `start`, or "" when there are none. */
function digitsAt(text: string, start: number): string {
  let end = start;
  for (let char = text[end]; char !== undefined && char >= "0" && char <= "9"; char = text[end]) {
    end += 1;
  }
  return text.slice(start, end);
}

/** `family-N`, `family-N-M`, or `family-N.M`, like `sonnet-4-5` or `opus-4.7`. */
function afterFamily(id: string, family: string): { at: number; version: ModelVersion } | null {
  const lower = id.toLowerCase();
  const marker = `${family}-`;
  for (let at = lower.indexOf(marker); at >= 0; at = lower.indexOf(marker, at + 1)) {
    const majorStart = at + marker.length;
    const major = digitsAt(lower, majorStart);
    if (!major) continue;
    const next = majorStart + major.length;
    const sep = lower[next];
    const minor = sep === "-" || sep === "." ? digitsAt(lower, next + 1) : "";
    return { at, version: { major: Number(major), ...(minor ? { minor: Number(minor) } : {}) } };
  }
  return null;
}

/** The leftmost `family-N[-M]` in the id, with the family it names. */
export function claudeFamily(
  modelId: string,
): { family: string; version: ModelVersion } | undefined {
  let best: { at: number; family: string; version: ModelVersion } | undefined;
  for (const family of ANTHROPIC_FAMILIES) {
    const found = afterFamily(modelId, family);
    if (found && (!best || found.at < best.at)) best = { ...found, family };
  }
  return best && { family: best.family, version: best.version };
}

/** The leftmost `family-N[-M]` in the id. */
export function familyFirstVersion(modelId: string): ModelVersion | undefined {
  return claudeFamily(modelId)?.version;
}

/** N of an OpenAI `gpt-N...` id. */
export function gptMajor(modelId: string): number | undefined {
  const leaf = modelId.trim().toLowerCase().split("/").at(-1) ?? "";
  const major = leaf.startsWith("gpt-") ? digitsAt(leaf, 4) : "";
  return major ? Number(major) : undefined;
}

function familyAt(id: string, start: number): boolean {
  return ANTHROPIC_FAMILIES.some((family) => id.startsWith(family, start));
}

/** `claude-N[-M]-family`, the older order, like `claude-3-5-sonnet-20241022`. */
export function versionFirstVersion(modelId: string): ModelVersion | undefined {
  const lower = modelId.toLowerCase();
  const marker = "claude-";
  for (let at = lower.indexOf(marker); at >= 0; at = lower.indexOf(marker, at + 1)) {
    const majorStart = at + marker.length;
    const major = digitsAt(lower, majorStart);
    const sep = lower[majorStart + major.length];
    if (!major || (sep !== "-" && sep !== ".")) continue;
    const next = majorStart + major.length + 1;
    const minor = digitsAt(lower, next);
    if (minor && lower[next + minor.length] === "-" && familyAt(lower, next + minor.length + 1)) {
      return { major: Number(major), minor: Number(minor) };
    }
    if (sep === "-" && familyAt(lower, next)) return { major: Number(major) };
  }
  return undefined;
}

/** OpenAI reasoning families take `max_completion_tokens`: gpt-5 and later, o1 to o9. */
export function usesCompletionTokens(modelId: string): boolean {
  const leaf = (modelId.trim().toLowerCase().split("/").at(-1) ?? "").trim();
  if (["gpt-5", "gpt-6", "gpt-7"].some((prefix) => leaf.startsWith(prefix))) return true;
  const second = leaf[1];
  return leaf[0] === "o" && second !== undefined && second >= "1" && second <= "9";
}
