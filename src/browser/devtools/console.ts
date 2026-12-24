import type { JSHandle, Page } from "playwright-core";
import type { BrowserLogEntry } from "../../../shared/browser";
import { markdownCode } from "../../util/markdown";
import type { TabLog } from "../types";
import { clip, fileName, oneLine, pageFunction, plural } from "./format";
import { type ConsoleDetail, current, NAVIGATION } from "./logs";
import { SourceMaps } from "./sourcemap";

export const CONSOLE_LEVELS = ["error", "warning", "info", "log", "debug"] as const;
export type ConsoleLevel = (typeof CONSOLE_LEVELS)[number];

const GROUPS = 40;
const MAPPED = 5;
const LIMIT = 6_000;

export interface ConsoleQuery {
  level?: ConsoleLevel | undefined;
  find?: string | undefined;
  all?: boolean | undefined;
}

interface Group {
  first: BrowserLogEntry;
  count: number;
}

const rank = (kind: string) =>
  kind === "error" || kind === "assert" ? 0 : kind === "warning" ? 1 : 2;

async function source(detail: ConsoleDetail | undefined, maps: SourceMaps): Promise<string> {
  const at = detail?.location;
  // Chrome places its own network messages at 1:1 of the resource: the address is what counts.
  if (at && at.line === 1 && at.column === 1) return `  [${oneLine(at.url, 120)}]`;
  if (at) {
    const original = await maps.locate(at.url, at.line, at.column);
    return `  [${original ?? `${fileName(at.url)}:${at.line}:${at.column}`}]`;
  }
  const frame = detail?.stack?.split("\n").find((line) => line.trim().startsWith("at "));
  if (!frame) return "";
  const mapped = await maps.mapStack(frame);
  const arrow = mapped.indexOf("  -> ");
  return `  [${arrow < 0 ? oneLine(frame.trim().slice(3), 120) : mapped.slice(arrow + 5)}]`;
}

/** Errors first, equal messages counted once. */
export async function listConsole(
  page: Page,
  log: TabLog<ConsoleDetail>,
  { level, find, all }: ConsoleQuery,
): Promise<string> {
  const messages = current(log, all).filter((entry) => entry.kind !== NAVIGATION);
  const since = all ? "in this tab" : "since the page loaded";
  const needle = find?.toLowerCase();
  const matched = messages.filter(
    (entry) =>
      (!level || entry.kind === level) && (!needle || entry.text.toLowerCase().includes(needle)),
  );
  if (!messages.length)
    return `The console is clean ${since}.${all ? "" : " Pass all: true to include earlier pages."}`;
  if (!matched.length)
    return `Nothing matches. ${plural(messages.length, "message")} ${since}; call browser_console without level and find to see them.`;
  const errors = messages.filter((entry) => rank(entry.kind) === 0).length;
  const warnings = messages.filter((entry) => rank(entry.kind) === 1).length;
  const groups = new Map<string, Group>();
  for (const entry of matched) {
    const at = log.detail(entry.id)?.location;
    const key = `${entry.kind}\n${entry.text}\n${at?.url}:${at?.line}`;
    const group = groups.get(key);
    if (group) group.count += 1;
    else groups.set(key, { first: entry, count: 1 });
  }
  const sorted = [...groups.values()].sort((a, b) => rank(a.first.kind) - rank(b.first.kind));
  const maps = new SourceMaps(page);
  const lines: string[] = [];
  let used = 0;
  for (const [index, { first, count }] of sorted.entries()) {
    const where = index < MAPPED ? await source(log.detail(first.id), maps) : "";
    const line = `#${first.id} ${first.kind}${count > 1 ? ` (x${count})` : ""} ${oneLine(first.text, 300)}${where}`;
    if (index >= GROUPS || used + line.length > LIMIT) break;
    used += line.length;
    lines.push(line);
  }
  const rest = sorted.length - lines.length;
  return [
    `${plural(errors, "error")}, ${plural(warnings, "warning")}, ${plural(messages.length - errors - warnings, "other message")} ${since} (${page.url()}).`,
    ...lines,
    ...(rest ? [`${rest} more messages left out. Narrow with level or find.`] : []),
    "Call browser_console with id for the arguments and the full stack.",
  ].join("\n");
}

/** One argument of a console call, one level deep. Runs in the page. */
const EXPAND = `(value) => {
  const short = (item) => {
    if (typeof item === "function") return "[function " + (item.name || "anonymous") + "]";
    if (item instanceof Error) return item.name + ": " + item.message;
    if (typeof Node !== "undefined" && item instanceof Node) {
      const id = item.id ? "#" + item.id : "";
      return "<" + item.nodeName.toLowerCase() + id + (item.isConnected ? "" : " detached") + ">";
    }
    if (Array.isArray(item)) return "Array(" + item.length + ")";
    if (item && typeof item === "object") return (item.constructor?.name ?? "Object") + " {...}";
    if (typeof item === "string") return JSON.stringify(item.length > 200 ? item.slice(0, 200) + "..." : item);
    return String(item);
  };
  if (value instanceof Error) return value.stack || short(value);
  if (!value || typeof value !== "object" || (typeof Node !== "undefined" && value instanceof Node))
    return short(value);
  const array = Array.isArray(value);
  const entries = array
    ? value.slice(0, 50).map((item) => short(item))
    : Object.entries(value).slice(0, 50).map(([key, item]) => key + ": " + short(item));
  const size = array ? value.length : Object.keys(value).length;
  if (size > 50) entries.push("... " + (size - 50) + " more");
  const head = array ? "Array(" + size + ") [" : (value.constructor?.name ?? "Object") + " {";
  return head + "\\n  " + entries.join("\\n  ") + "\\n" + (array ? "]" : "}");
}`;

async function expand(handle: JSHandle): Promise<string | undefined> {
  try {
    return (await handle.evaluate(pageFunction(EXPAND))) as string;
  } catch {
    return undefined; // The page that logged it has been left.
  }
}

export async function consoleDetail(
  page: Page,
  log: TabLog<ConsoleDetail>,
  id: number,
): Promise<string> {
  const entry = log.entries().find((item) => item.id === id);
  const detail = log.detail(id);
  if (!entry || !detail)
    throw new Error(`No console message #${id}. Call browser_console without id to list them.`);
  const maps = new SourceMaps(page);
  const out = [`#${id} ${entry.kind}: ${clip(entry.text, 2_000)}`];
  const at = detail.location;
  if (at) {
    const original = await maps.locate(at.url, at.line, at.column);
    out.push(`At ${at.url}:${at.line}:${at.column}${original ? `  -> ${original}` : ""}`);
  }
  if (detail.message) {
    const args = await Promise.all(detail.message.args().map(expand));
    if (args.some((value) => value === undefined))
      out.push("Arguments are gone with the page that logged them.");
    else if (args.length) out.push("Arguments:", markdownCode(clip(args.join("\n"), 4_000)));
  }
  if (detail.stack)
    out.push("Stack:", markdownCode(clip(await maps.mapStack(detail.stack), 4_000)));
  return out.join("\n");
}
