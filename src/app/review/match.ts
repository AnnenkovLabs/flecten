/** Path patterns of an area: a file, a directory, or a glob with `*` and `**`. No regex. */

/** Normalizes a pattern typed by a person or proposed by a model. */
export function cleanPattern(pattern: string): string {
  let clean = pattern.trim().split("\\").join("/");
  while (clean.startsWith("./")) clean = clean.slice(2);
  while (clean.startsWith("/")) clean = clean.slice(1);
  while (clean.endsWith("/")) clean = clean.slice(0, -1);
  return clean;
}

/** `*` matches any run of characters inside one path segment. */
function segmentMatches(pattern: string, name: string): boolean {
  if (!pattern.includes("*")) return pattern === name;
  const parts = pattern.split("*");
  const first = parts[0] ?? "";
  const last = parts[parts.length - 1] ?? "";
  if (!name.startsWith(first)) return false;
  let at = first.length;
  for (let index = 1; index < parts.length - 1; index += 1) {
    const part = parts[index] ?? "";
    const found = name.indexOf(part, at);
    if (found < 0) return false;
    at = found + part.length;
  }
  return name.length - last.length >= at && name.endsWith(last);
}

function segmentsMatch(
  pattern: readonly string[],
  path: readonly string[],
  patternAt: number,
  pathAt: number,
): boolean {
  let p = patternAt;
  let s = pathAt;
  while (p < pattern.length) {
    const part = pattern[p] ?? "";
    if (part === "**") {
      if (p === pattern.length - 1) return true;
      for (let skip = s; skip <= path.length; skip += 1) {
        if (segmentsMatch(pattern, path, p + 1, skip)) return true;
      }
      return false;
    }
    if (s >= path.length || !segmentMatches(part, path[s] ?? "")) return false;
    p += 1;
    s += 1;
  }
  // The pattern is used up: it names the path itself or one of its directories.
  return true;
}

/** True when the pattern names the file, a directory above it, or a glob that covers it. */
export function matchesPattern(pattern: string, path: string): boolean {
  const clean = cleanPattern(pattern);
  if (clean.length === 0) return false;
  return segmentsMatch(clean.split("/"), path.split("/"), 0, 0);
}

/** Files covered by at least one pattern, in the order of `files`. */
export function selectPaths(patterns: readonly string[], files: readonly string[]): string[] {
  const clean = patterns.map(cleanPattern).filter((pattern) => pattern.length > 0);
  if (clean.length === 0) return [];
  const split = clean.map((pattern) => pattern.split("/"));
  return files.filter((file) => {
    const segments = file.split("/");
    return split.some((pattern) => segmentsMatch(pattern, segments, 0, 0));
  });
}
