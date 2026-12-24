/**
 * Turns Playwright's AI aria snapshot (YAML) into the compact outline the model reads:
 * no link addresses, no cursor marks, no empty wrappers, no password values.
 */

export interface OutlineLine {
  depth: number;
  /** The line without its indentation. */
  text: string;
  role: string;
  named: boolean;
  ref?: string;
  /** It shows a value, such as the text of a paragraph. */
  said?: boolean;
  /** Where it is in the viewport, when the snapshot was taken with boxes. */
  box?: Box;
}

export interface Box {
  x: number;
  y: number;
  width: number;
  height: number;
}

interface Node {
  role: string;
  name?: string;
  attrs: string[];
  ref?: string;
  value?: string;
  box?: Box;
  clickable: boolean;
  children: Node[];
}

export const INTERACTIVE = new Set([
  "button",
  "checkbox",
  "combobox",
  "link",
  "listbox",
  "menuitem",
  "menuitemcheckbox",
  "menuitemradio",
  "radio",
  "searchbox",
  "slider",
  "spinbutton",
  "switch",
  "tab",
  "textbox",
  "treeitem",
]);
const LANDMARKS = new Set([
  "alert",
  "alertdialog",
  "banner",
  "complementary",
  "contentinfo",
  "dialog",
  "form",
  "heading",
  "iframe",
  "main",
  "navigation",
  "region",
  "search",
]);

export const OUTLINE_LIMIT = 8_000;
export const CHANGES_LIMIT = 3_000;

/** Reads a JSON string that starts at `from`; returns it and the position after it. */
function quoted(line: string, from: number): [string, number] {
  let at = from + 1;
  while (at < line.length && line[at] !== '"') at += line[at] === "\\" ? 2 : 1;
  const raw = line.slice(from, at + 1);
  try {
    return [String(JSON.parse(raw)), at + 1];
  } catch {
    return [raw.slice(1, -1), at + 1];
  }
}

function scalar(value: string): string {
  if (value.length > 1 && value.startsWith('"') && value.endsWith('"')) return quoted(value, 0)[0];
  if (value.length > 1 && value.startsWith("'") && value.endsWith("'"))
    return value.slice(1, -1).replaceAll("''", "'");
  return value;
}

/** `role "name" [attr] [attr]`, optionally followed by `: value`. */
function parseKey(line: string): Node {
  let at = 0;
  while (at < line.length && line[at] !== " " && line[at] !== ":") at += 1;
  const node: Node = { role: line.slice(0, at), attrs: [], clickable: false, children: [] };
  while (line[at] === " ") {
    at += 1;
    if (line[at] === '"') [node.name, at] = quoted(line, at);
    else if (line[at] === "[") {
      const end = line.indexOf("]", at);
      const attr = line.slice(at + 1, end < 0 ? line.length : end);
      if (attr.startsWith("ref=")) node.ref = attr.slice(4);
      else if (attr === "cursor=pointer") node.clickable = true;
      else if (attr.startsWith("box=")) {
        const [x = 0, y = 0, width = 0, height = 0] = attr.slice(4).split(",").map(Number);
        node.box = { x, y, width, height };
      } else if (attr !== "active") node.attrs.push(attr);
      at = end < 0 ? line.length : end + 1;
    } else break;
  }
  if (line[at] === ":") {
    const value = line.slice(at + 1).trim();
    if (value) node.value = scalar(value);
  }
  return node;
}

function parseLine(content: string): Node {
  if (!content.startsWith("'")) return parseKey(content);
  // A key that needs quoting in YAML stands in single quotes, doubled inside.
  let at = 1;
  let key = "";
  while (at < content.length) {
    if (content[at] === "'") {
      if (content[at + 1] !== "'") break;
      at += 1;
    }
    key += content[at];
    at += 1;
  }
  const node = parseKey(key);
  const rest = content.slice(at + 1);
  if (rest.startsWith(":")) {
    const value = rest.slice(1).trim();
    if (value) node.value = scalar(value);
  }
  return node;
}

function parseSnapshot(yaml: string): Node[] {
  const roots: Node[] = [];
  const open: { indent: number; node: Node }[] = [];
  for (const line of yaml.split("\n")) {
    let indent = 0;
    while (line[indent] === " ") indent += 1;
    if (!line.startsWith("- ", indent)) continue;
    const node = parseLine(line.slice(indent + 2));
    while (open.length && (open.at(-1)?.indent ?? 0) >= indent) open.pop();
    (open.at(-1)?.node.children ?? roots).push(node);
    open.push({ indent, node });
  }
  return roots;
}

const EDITABLE = new Set(["combobox", "generic", "searchbox", "spinbutton", "textbox"]);

/**
 * The compact lines of a snapshot. `secrets` are values that must never be shown, `typed` are
 * values not shown in the fields that hold them.
 */
export function outlineLines(
  yaml: string,
  secrets: ReadonlySet<string> = new Set(),
  typed: ReadonlySet<string> = new Set(),
): OutlineLine[] {
  const lines: OutlineLine[] = [];
  // Boxes inside a frame count from the frame's own corner.
  const walk = (node: Node, depth: number, left: number, top: number) => {
    // `/url` and other properties of the element above.
    if (node.role.startsWith("/")) return;
    const empty =
      node.role === "generic" && !node.name && node.value === undefined && !node.clickable;
    // A list item around one thing says nothing that this thing does not.
    const inside = node.children.filter((child) => !child.role.startsWith("/"));
    const wrapper =
      node.role === "listitem" && !node.name && node.value === undefined && inside.length === 1;
    if (empty || wrapper) {
      for (const child of node.children) walk(child, depth, left, top);
      return;
    }
    const hidden =
      node.value !== undefined &&
      (secrets.has(node.value) || (EDITABLE.has(node.role) && typed.has(node.value)));
    const value = hidden ? "(hidden)" : node.value;
    let text = `- ${node.role}`;
    if (node.name) text += ` ${JSON.stringify(node.name)}`;
    for (const attr of node.attrs) text += ` [${attr}]`;
    if (node.ref) text += ` [ref=${node.ref}]`;
    if (value !== undefined) text += `: ${value}`;
    const box = node.box && { ...node.box, x: node.box.x + left, y: node.box.y + top };
    lines.push({
      depth,
      text,
      role: node.clickable && node.role === "generic" ? "button" : node.role,
      named: Boolean(node.name),
      ...(node.ref ? { ref: node.ref } : {}),
      ...(value !== undefined ? { said: true } : {}),
      ...(box ? { box } : {}),
    });
    const frame = node.role === "iframe" && box;
    for (const child of node.children)
      walk(child, depth + 1, frame ? frame.x : left, frame ? frame.y : top);
  };
  for (const node of parseSnapshot(yaml)) walk(node, 0, 0, 0);
  return lines;
}

const print = (line: OutlineLine) => `${"  ".repeat(line.depth)}${line.text}`;

const CUT = "...";

/** Past the limit: headings, landmarks and controls first, then text, in page order. */
function capped(lines: readonly OutlineLine[], limit: number): string {
  const whole = lines.map(print).join("\n");
  if (whole.length <= limit) return whole;
  const keep = new Set<number>();
  let room = limit - 120;
  const important = (line: OutlineLine) => INTERACTIVE.has(line.role) || LANDMARKS.has(line.role);
  for (const first of [true, false]) {
    lines.forEach((line, index) => {
      if (keep.has(index) || important(line) !== first) return;
      // With what it stands in, or it would seem to belong to the line before.
      const own = [...ancestors(lines, index), index].filter((at) => !keep.has(at));
      const size = own.reduce((sum, at) => sum + print(lines[at] as OutlineLine).length + 1, 0);
      if (size > room) return;
      room -= size;
      for (const at of own) keep.add(at);
    });
  }
  const shown: string[] = [];
  lines.forEach((line, index) => {
    if (keep.has(index)) shown.push(print(line));
    else if (shown.at(-1) !== CUT) shown.push(CUT);
  });
  return `${shown.join("\n")}\n${lines.length - keep.size} lines left out at each ${CUT}. browser_look with \`find\` or \`ref\` shows them, browser_read has the text.`;
}

/** Index after the last line under `lines[index]`. */
function subtreeEnd(lines: readonly OutlineLine[], index: number): number {
  const depth = lines[index]?.depth ?? 0;
  let end = index + 1;
  while (end < lines.length && (lines[end]?.depth ?? 0) > depth) end += 1;
  return end;
}

function ancestors(lines: readonly OutlineLine[], index: number): number[] {
  const found: number[] = [];
  let depth = lines[index]?.depth ?? 0;
  for (let at = index - 1; at >= 0 && depth > 0; at -= 1) {
    if ((lines[at]?.depth ?? 0) >= depth) continue;
    depth = lines[at]?.depth ?? 0;
    found.unshift(at);
  }
  return found;
}

export function renderOutline(
  lines: readonly OutlineLine[],
  options: { find?: string | undefined; ref?: string | undefined; limit?: number } = {},
): string {
  const limit = options.limit ?? OUTLINE_LIMIT;
  let shown = lines;
  if (options.ref) {
    const at = lines.findIndex((line) => line.ref === options.ref);
    if (at < 0)
      return `There is no ${options.ref} on the page now. Call browser_look for the refs.`;
    shown = lines.slice(at, subtreeEnd(lines, at));
  }
  if (options.find) {
    const wanted = options.find.toLowerCase();
    const keep = new Set<number>();
    shown.forEach((line, index) => {
      if (!line.text.toLowerCase().includes(wanted)) return;
      for (const at of ancestors(shown, index)) keep.add(at);
      for (let at = index; at < subtreeEnd(shown, index); at += 1) keep.add(at);
    });
    if (!keep.size)
      return `Nothing on the page matches "${options.find}". Try another word, browser_read for the text, or scroll to load more.`;
    shown = shown.filter((_, index) => keep.has(index));
  }
  return capped(shown, limit) || "The page shows nothing yet.";
}

/** Added and changed lines under their nearest named ancestors, and how many went away. */
export function outlineChanges(
  before: readonly OutlineLine[],
  after: readonly OutlineLine[],
): string {
  const old = new Map<string, number>();
  for (const line of before) old.set(line.text, (old.get(line.text) ?? 0) + 1);
  const keep = new Set<number>();
  const added: number[] = [];
  after.forEach((line, index) => {
    const left = old.get(line.text) ?? 0;
    if (left > 0) old.set(line.text, left - 1);
    else added.push(index);
  });
  for (const index of added) {
    for (const at of ancestors(after, index)) {
      const line = after[at];
      if (line && (line.named || LANDMARKS.has(line.role))) keep.add(at);
    }
    keep.add(index);
  }
  const refs = new Set(after.flatMap((line) => (line.ref ? [line.ref] : [])));
  const goneRefs = before.filter((line) => line.ref && !refs.has(line.ref)).length;
  const goneText = before.filter((line) => !line.ref && (old.get(line.text) ?? 0) > 0).length;
  const gone = goneRefs + goneText;
  if (!added.length && !gone) return "";
  const shown = after.filter((_, index) => keep.has(index));
  return [capped(shown, CHANGES_LIMIT), gone ? `Elements that are no longer there: ${gone}` : ""]
    .filter(Boolean)
    .join("\n");
}
