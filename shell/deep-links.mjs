import { isAbsolute } from "node:path";
import { statSync } from "node:fs";

const SCHEMES = new Set(["flecten:", "liquid-harness:"]);

/** Links select an existing task; they never contain commands, prompts or executable paths. */
export function parseSessionLink(value) {
  if (typeof value !== "string" || value.length > 8192) return null;
  try {
    const url = new URL(value);
    if (!SCHEMES.has(url.protocol) || url.hostname !== "session" || url.username || url.password || url.port || url.hash) return null;
    if ([...url.searchParams.keys()].some((key) => key !== "project")) return null;
    if (url.searchParams.getAll("project").length !== 1) return null;
    const rawId = decodeURIComponent(url.pathname.slice(1));
    const id = rawId.endsWith("/") ? rawId.slice(0, -1) : rawId;
    if (!id || id.length > 128 || [...id].some((char) => !"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789_-".includes(char))) return null;
    const project = url.searchParams.get("project");
    if (!project || !isAbsolute(project) || project.includes("\0")) return null;
    return { id, project };
  } catch { return null; }
}

const WORD = "abcdefghijklmnopqrstuvwxyz0123456789";
const NAME = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789._-";
const digits = (text, max) => text.length > 0 && text.length <= max && [...text].every((char) => char >= "0" && char <= "9") && text[0] !== "0";

/** `flecten://line/<line id>?repo=<owner/name>&number=<n>&comment=<id>` opens that line's chat; it never starts work. */
export function parseLineLink(value) {
  if (typeof value !== "string" || value.length > 1024) return null;
  try {
    const url = new URL(value);
    if (!SCHEMES.has(url.protocol) || url.hostname !== "line" || url.username || url.password || url.port || url.hash) return null;
    const keys = [...url.searchParams.keys()];
    if (keys.length !== 3 || !["repo", "number", "comment"].every((key) => url.searchParams.getAll(key).length === 1)) return null;
    const lineId = decodeURIComponent(url.pathname.slice(1));
    const repo = url.searchParams.get("repo");
    const number = url.searchParams.get("number");
    const comment = url.searchParams.get("comment");
    const parts = repo.split("/");
    if (!lineId || lineId.length > 40 || lineId.startsWith("-") || lineId.endsWith("-") || [...lineId].some((char) => char !== "-" && !WORD.includes(char))) return null;
    if (parts.length !== 2 || parts.some((part) => !part || part === "." || part === ".." || part.length > 100 || [...part].some((char) => !NAME.includes(char)))) return null;
    if (!digits(number, 9) || !digits(comment, 15)) return null;
    return { lineId, repo, number: Number(number), comment: Number(comment) };
  } catch { return null; }
}

const BASE64URL = `${NAME.replace(".", "")}=`;

/** `flecten://mcp/add` offers a server in the window; it never adds or connects anything. */
export function parseMcpLink(value) {
  if (typeof value !== "string" || value.length > 8192) return null;
  try {
    const url = new URL(value);
    if (url.protocol !== "flecten:" || url.hostname !== "mcp" || url.pathname !== "/add" || url.username || url.password || url.port || url.hash) return null;
    const keys = [...url.searchParams.keys()];
    if (keys.some((key) => !["config", "url", "name"].includes(key)) || new Set(keys).size !== keys.length) return null;
    const config = url.searchParams.get("config");
    const address = url.searchParams.get("url");
    if ((config === null) === (address === null)) return null;
    if (config !== null && (!config || [...config].some((char) => !BASE64URL.includes(char)))) return null;
    if (address !== null && !["http:", "https:"].includes(new URL(address).protocol)) return null;
    return { type: "mcp.link", text: value };
  } catch { return null; }
}

export function installSessionLinks({ app, automated, openProject, emit, focus, argv = process.argv }) {
  let pending = null;
  let pendingLine = null;
  let pendingMcp = null;
  let listening = false;
  const existing = (value) => {
    const link = parseSessionLink(value);
    if (!link) return null;
    try { return statSync(link.project).isDirectory() ? link : null; } catch { return null; }
  };
  const receive = (value) => {
    const mcp = parseMcpLink(value);
    if (mcp) {
      focus();
      if (listening) emit(mcp);
      else pendingMcp = mcp;
      return true;
    }
    const line = parseLineLink(value);
    if (line) {
      focus();
      if (listening) emit({ type: "line.open", ...line });
      else pendingLine = line;
      return true;
    }
    const link = existing(value);
    if (!link) return false;
    pending = link;
    if (openProject(link.project) === null) pending = null;
    focus();
    if (listening && pending) { pending = null; emit({ type: "session.open", id: link.id }); }
    return true;
  };
  app.on("open-url", (event, value) => { event.preventDefault(); receive(value); });
  app.on("second-instance", (_event, args) => { for (const value of args ?? []) if (receive(value)) break; });
  // Register only installed apps: development and hidden test launches do not change OS defaults.
  if (!automated && app.isPackaged) {
    app.setAsDefaultProtocolClient("flecten");
    app.setAsDefaultProtocolClient("liquid-harness");
  }
  for (const value of argv) {
    pendingMcp = parseMcpLink(value);
    if (pendingMcp) break;
    const line = parseLineLink(value);
    if (line) { pendingLine = line; break; }
    const link = existing(value);
    if (link) { pending = link; openProject(link.project); break; }
  }
  return {
    listening() { listening = true; },
    status() {
      if (listening && pendingMcp) {
        emit(pendingMcp);
        pendingMcp = null;
      }
      if (listening && pendingLine) {
        emit({ type: "line.open", ...pendingLine });
        pendingLine = null;
      }
      if (!listening || !pending) return;
      const { id } = pending;
      pending = null;
      emit({ type: "session.open", id });
    },
  };
}
