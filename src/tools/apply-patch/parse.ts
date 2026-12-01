export type HunkLineKind = "context" | "add" | "delete";

export interface HunkLine {
  kind: HunkLineKind;
  text: string;
}

export interface Hunk {
  anchor?: string;
  eof?: boolean;
  lines: HunkLine[];
}

export interface PatchFile {
  kind: "add" | "update" | "delete";
  path: string;
  moveTo?: string;
  hunks: Hunk[];
  content: string[];
  line: number;
}

const BEGIN = "*** Begin Patch";
const END = "*** End Patch";
const ADD_FILE = "*** Add File: ";
const UPDATE_FILE = "*** Update File: ";
const DELETE_FILE = "*** Delete File: ";
const MOVE_TO = "*** Move to: ";
const END_OF_FILE = "*** End of File";

function headerPath(line: string, prefix: string, lineNumber: number): string {
  const path = line.slice(prefix.length).trim();
  if (path.length === 0) {
    throw new Error(`Line ${lineNumber}: ${prefix.trim()} needs a path`);
  }
  return path;
}

/** Extracts an optional inline context anchor from `@@ <context>` or `@@ -a,b +c,d @@ <context>`. */
function parseHunkAnchor(line: string): string | undefined {
  const rest = line.slice(2).trim();
  if (rest.length === 0) return undefined;
  if (rest.startsWith("-")) {
    const closing = rest.indexOf("@@");
    if (closing >= 0) {
      const trailing = rest.slice(closing + 2).trim();
      return trailing.length > 0 ? trailing : undefined;
    }
  }
  return rest;
}

function validateFiles(files: PatchFile[]): void {
  if (files.length === 0) throw new Error("Patch has no files");
  const claimed = new Map<string, number>();
  const claim = (path: string, line: number): void => {
    const previous = claimed.get(path);
    if (previous !== undefined) {
      throw new Error(
        `Line ${line}: ${path} is already changed by the file section at line ${previous}`,
      );
    }
    claimed.set(path, line);
  };
  for (const file of files) {
    if (file.path.length === 0) throw new Error(`Line ${file.line}: empty file path`);
    claim(file.path, file.line);
    if (file.kind !== "update") continue;
    if (file.hunks.length > 1) {
      file.hunks = file.hunks.filter(
        (hunk) => hunk.lines.length > 0 || hunk.anchor !== undefined || hunk.eof === true,
      );
    }
    if (file.hunks.length === 0 && file.moveTo === undefined) {
      throw new Error(
        `Line ${file.line}: Update File needs at least one @@ hunk or a *** Move to line`,
      );
    }
    let sawChange = false;
    for (const [index, hunk] of file.hunks.entries()) {
      if (hunk.lines.length === 0 && hunk.anchor === undefined) {
        throw new Error(`Line ${file.line}: hunk ${index + 1} is empty`);
      }
      if (hunk.lines.some((line) => line.kind === "add" || line.kind === "delete")) {
        sawChange = true;
      }
    }
    if (!sawChange && file.moveTo === undefined) {
      throw new Error(
        `Line ${file.line}: Update File has no changed lines; at least one hunk needs + or - lines`,
      );
    }
    if (file.moveTo !== undefined) {
      if (file.moveTo === file.path) {
        throw new Error(`Line ${file.line}: Move to must point at a different path`);
      }
      claim(file.moveTo, file.line);
    }
  }
}

export function parseApplyPatch(patch: string): PatchFile[] {
  const source = patch.startsWith("\uFEFF") ? patch.slice(1) : patch;
  const lines = source.replaceAll("\r\n", "\n").split("\n");
  let index = 0;
  while (lines[index] === "") index += 1;
  if (lines[index] !== BEGIN) throw new Error(`Patch must start with ${BEGIN}`);
  index += 1;
  const files: PatchFile[] = [];
  let current: PatchFile | undefined;
  let hunk: Hunk | undefined;
  let ended = false;
  const begin = (kind: PatchFile["kind"], path: string, line: number): void => {
    current = { kind, path, hunks: [], content: [], line };
    files.push(current);
    hunk = undefined;
  };
  for (; index < lines.length; index += 1) {
    const line = lines[index] ?? "";
    const lineNumber = index + 1;

    if (line === END) {
      ended = true;
      index += 1;
      break;
    }
    if (line.startsWith(ADD_FILE)) {
      begin("add", headerPath(line, ADD_FILE, lineNumber), lineNumber);
      continue;
    }
    if (line.startsWith(UPDATE_FILE)) {
      begin("update", headerPath(line, UPDATE_FILE, lineNumber), lineNumber);
      continue;
    }
    if (line.startsWith(DELETE_FILE)) {
      begin("delete", headerPath(line, DELETE_FILE, lineNumber), lineNumber);
      continue;
    }
    if (line.startsWith(MOVE_TO)) {
      if (current === undefined || current.kind !== "update") {
        throw new Error(`Line ${lineNumber}: ${MOVE_TO.trim()} is only valid inside Update File`);
      }
      if (current.moveTo !== undefined) {
        throw new Error(`Line ${lineNumber}: Move to is already set for ${current.path}`);
      }
      current.moveTo = headerPath(line, MOVE_TO, lineNumber);
      hunk = undefined;
      continue;
    }
    if (line === END_OF_FILE) {
      if (current === undefined || current.kind !== "update" || hunk === undefined) {
        throw new Error(`Line ${lineNumber}: ${END_OF_FILE} is only valid inside an update hunk`);
      }
      hunk.eof = true;
      continue;
    }
    if (line.startsWith("@@")) {
      if (current === undefined || current.kind !== "update") {
        throw new Error(`Line ${lineNumber}: @@ is only valid inside Update File`);
      }
      const anchor = parseHunkAnchor(line);
      hunk = { lines: [], ...(anchor === undefined ? {} : { anchor }) };
      current.hunks.push(hunk);
      continue;
    }
    if (line.startsWith("*** ")) {
      throw new Error(`Line ${lineNumber}: unknown patch header ${line.slice(0, 40)}`);
    }
    if (current === undefined) {
      throw new Error(`Line ${lineNumber}: expected a file header`);
    }
    if (current.kind === "add") {
      if (!line.startsWith("+")) {
        throw new Error(`Line ${lineNumber}: Add File content must start with +`);
      }
      current.content.push(line.slice(1));
      continue;
    }
    if (current.kind === "delete") {
      throw new Error(`Line ${lineNumber}: Delete File does not take content`);
    }
    if (hunk === undefined) {
      if (line === "") continue;
      throw new Error(`Line ${lineNumber}: expected @@ before update content`);
    }
    if (line === "") {
      hunk.lines.push({ kind: "context", text: "" });
      continue;
    }
    if (line.startsWith("+")) {
      hunk.lines.push({ kind: "add", text: line.slice(1) });
      continue;
    }
    if (line.startsWith("-")) {
      hunk.lines.push({ kind: "delete", text: line.slice(1) });
      continue;
    }
    if (line.startsWith(" ")) {
      hunk.lines.push({ kind: "context", text: line.slice(1) });
      continue;
    }
    if (line.startsWith("\\")) continue;
    throw new Error(`Line ${lineNumber}: hunk line must start with a space, + or -`);
  }
  if (!ended) throw new Error(`Patch must end with ${END}`);
  for (; index < lines.length; index += 1) {
    if ((lines[index] ?? "").trim().length > 0) {
      throw new Error(`Line ${index + 1}: unexpected text after ${END}`);
    }
  }
  validateFiles(files);
  return files;
}
