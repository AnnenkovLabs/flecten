/** Unified diff and name-status parsing with string operations only. */

export type DiffStatus = "added" | "modified" | "deleted" | "renamed";

export interface FileDiff {
  path: string;
  oldPath?: string;
  status: DiffStatus;
  binary: boolean;
  additions: number;
  deletions: number;
  /** Inclusive line ranges of the new file that the change added or touched. */
  changed: Array<[number, number]>;
  patch: string;
}

export interface NameStatus {
  path: string;
  oldPath?: string;
  status: DiffStatus;
}

const SECTION = "diff --git ";

function unquote(path: string): string {
  const clean = path.endsWith("\t") ? path.slice(0, -1) : path;
  // ponytail: git C-quotes paths with control characters; the quotes go, the escapes stay.
  if (clean.length >= 2 && clean.startsWith('"') && clean.endsWith('"')) return clean.slice(1, -1);
  return clean;
}

function sidePath(line: string, marker: string, prefix: string): string | undefined {
  const value = unquote(line.slice(marker.length));
  if (value === "/dev/null") return undefined;
  return value.startsWith(prefix) ? value.slice(prefix.length) : value;
}

function headerPath(header: string): string | undefined {
  const at = header.lastIndexOf(" b/");
  return at < 0 ? undefined : unquote(header.slice(at + 3));
}

/** First number of a hunk side such as `12,4` or `12`. */
function leadingNumber(text: string): number {
  let value = 0;
  for (const char of text) {
    if (char < "0" || char > "9") break;
    value = value * 10 + (char.charCodeAt(0) - 48);
  }
  return value;
}

/** New-file start line of a hunk header such as `@@ -12,4 +15,6 @@`. */
function hunkStart(line: string): number | undefined {
  if (!line.startsWith("@@ -")) return undefined;
  const plus = line.indexOf(" +");
  return plus < 0 ? undefined : leadingNumber(line.slice(plus + 2));
}

function addChanged(ranges: Array<[number, number]>, line: number): void {
  const at = Math.max(1, line);
  const last = ranges[ranges.length - 1];
  if (last && at <= last[1] + 1) {
    if (at > last[1]) last[1] = at;
    return;
  }
  ranges.push([at, at]);
}

function parseSection(lines: readonly string[]): FileDiff | undefined {
  let oldPath: string | undefined;
  let newPath: string | undefined;
  let renamedFrom: string | undefined;
  let renamedTo: string | undefined;
  let added = false;
  let deleted = false;
  let binary = false;
  let additions = 0;
  let deletions = 0;
  let cursor = 0;
  let inHunk = false;
  const changed: Array<[number, number]> = [];
  for (let index = 1; index < lines.length; index += 1) {
    const line = lines[index] ?? "";
    const start = hunkStart(line);
    if (start !== undefined) {
      inHunk = true;
      cursor = start;
      continue;
    }
    if (!inHunk) {
      if (line.startsWith("new file mode")) added = true;
      else if (line.startsWith("deleted file mode")) deleted = true;
      else if (line.startsWith("rename from ")) renamedFrom = unquote(line.slice(12));
      else if (line.startsWith("rename to ")) renamedTo = unquote(line.slice(10));
      else if (line.startsWith("Binary files ") || line === "GIT binary patch") binary = true;
      else if (line.startsWith("--- ")) oldPath = sidePath(line, "--- ", "a/");
      else if (line.startsWith("+++ ")) newPath = sidePath(line, "+++ ", "b/");
      continue;
    }
    const mark = line[0];
    if (mark === "+") {
      additions += 1;
      addChanged(changed, cursor);
      cursor += 1;
    } else if (mark === "-") {
      deletions += 1;
      addChanged(changed, cursor);
    } else if (mark === " ") {
      cursor += 1;
    }
  }
  const path = newPath ?? renamedTo ?? oldPath ?? headerPath(lines[0] ?? "");
  if (!path) return undefined;
  let status: DiffStatus = "modified";
  if (deleted) status = "deleted";
  else if (added) status = "added";
  else if (renamedFrom) status = "renamed";
  return {
    path,
    ...(status === "renamed" && renamedFrom ? { oldPath: renamedFrom } : {}),
    status,
    binary,
    additions,
    deletions,
    changed,
    patch: lines.join("\n"),
  };
}

/** Splits `git diff` output into files with their changed line ranges in the new version. */
export function parseUnifiedDiff(text: string): FileDiff[] {
  const files: FileDiff[] = [];
  let section: string[] = [];
  const flush = (): void => {
    if (section.length === 0) return;
    const parsed = parseSection(section);
    if (parsed) files.push(parsed);
    section = [];
  };
  for (const raw of text.split("\n")) {
    const line = raw.endsWith("\r") ? raw.slice(0, -1) : raw;
    const opens = line.startsWith(SECTION);
    if (opens) flush();
    if (opens || section.length > 0) section.push(line);
  }
  flush();
  return files;
}

/** Parses `git diff --name-status -z`: a status token, then one path, or two for a rename. */
export function parseNameStatus(text: string): NameStatus[] {
  const tokens = text.split("\0");
  const entries: NameStatus[] = [];
  let index = 0;
  while (index < tokens.length) {
    const code = tokens[index] ?? "";
    index += 1;
    if (code.length === 0) continue;
    const letter = code[0];
    if (letter === "R" || letter === "C") {
      const oldPath = tokens[index] ?? "";
      const path = tokens[index + 1] ?? "";
      index += 2;
      if (path) entries.push({ path, oldPath, status: letter === "R" ? "renamed" : "added" });
      continue;
    }
    const path = tokens[index] ?? "";
    index += 1;
    if (!path) continue;
    let status: DiffStatus = "modified";
    if (letter === "A") status = "added";
    else if (letter === "D") status = "deleted";
    entries.push({ path, status });
  }
  return entries;
}
