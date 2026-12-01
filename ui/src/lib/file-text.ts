/** Line numbers for the gutter, one per line of text. */
export function lineNumbers(text: string): string {
  const lines = text.endsWith("\n") ? text.slice(0, -1).split("\n") : text.split("\n");
  return lines.map((_, index) => String(index + 1)).join("\n");
}

/** Folder and name apart, so a long path loses its middle and keeps the file name. */
export function splitPath(path: string): { dir: string; name: string } {
  const cut = path.lastIndexOf("/");
  return cut < 0
    ? { dir: "", name: path }
    : { dir: path.slice(0, cut + 1), name: path.slice(cut + 1) };
}

export interface FileReference {
  path: string;
  line?: number;
}

function isDigit(char: string): boolean {
  return char >= "0" && char <= "9";
}

function parsePositiveInt(value: string): number | undefined {
  if (value.length === 0) return undefined;
  for (let index = 0; index < value.length; index += 1) {
    if (!isDigit(value.charAt(index))) return undefined;
  }
  const parsed = Number.parseInt(value, 10);
  return Number.isInteger(parsed) && parsed >= 1 ? parsed : undefined;
}

function parseHashLine(hash: string): number | undefined {
  const body = hash.startsWith("#L") || hash.startsWith("#l") ? hash.slice(2) : "";
  if (!body) return undefined;
  const dash = body.indexOf("-");
  const first = dash >= 0 ? body.slice(0, dash) : body;
  const rest = dash >= 0 ? body.slice(dash + 1) : "";
  if (dash >= 0) {
    const end = rest.startsWith("L") || rest.startsWith("l") ? rest.slice(1) : rest;
    if (parsePositiveInt(end) === undefined) return undefined;
  }
  return parsePositiveInt(first);
}

function isLineTail(tail: string): boolean {
  if (!tail || !isDigit(tail.charAt(0))) return false;
  let lastWasSeparator = false;
  for (let index = 0; index < tail.length; index += 1) {
    const char = tail.charAt(index);
    if (isDigit(char)) {
      lastWasSeparator = false;
    } else if (char === ":" || char === "-" || char === ",") {
      if (lastWasSeparator) return false;
      lastWasSeparator = true;
    } else {
      return false;
    }
  }
  return !lastWasSeparator;
}

function leadingNumber(value: string): number | undefined {
  let end = 0;
  while (end < value.length && isDigit(value.charAt(end))) end += 1;
  return parsePositiveInt(value.slice(0, end));
}

function decodePath(raw: string): string {
  try {
    return decodeURIComponent(raw);
  } catch {
    return raw;
  }
}

/** Extracts a workspace file path and optional 1-based start line from citations like `a/b.ts:50-55` or `a/b.ts#L50`. */
export function parseFileReference(raw: string): FileReference {
  let text = raw.trim();
  if (!text) return { path: "" };

  let line: number | undefined;
  const hash = text.lastIndexOf("#");
  if (hash > 0) {
    const parsed = parseHashLine(text.slice(hash));
    if (parsed !== undefined) {
      line = parsed;
      text = text.slice(0, hash);
    }
  }

  if (line === undefined) {
    // Strip trailing `:line`, `:line:col`, `:start-end`, or `:line1,line2` while preserving `C:`.
    let candidate = text.length;
    while (candidate > 2) {
      const colon = text.lastIndexOf(":", candidate - 1);
      if (colon <= 1) break;
      const tail = text.slice(colon + 1);
      if (!isLineTail(tail)) break;
      line = leadingNumber(tail);
      candidate = colon;
    }
    if (line !== undefined) text = text.slice(0, candidate);
  }

  const cleaned = decodePath(text);
  return line === undefined ? { path: cleaned } : { path: cleaned, line };
}
