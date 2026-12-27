import { join } from "node:path";
import type { Request } from "playwright-core";
import type { BrowserLogEntry } from "../../../shared/browser";
import type { TabLog } from "../types";
import { bytes, clip, markdownCode, ms, plural } from "./format";
import { current, NAVIGATION, type NetworkDetail } from "./logs";

export const RESOURCE_TYPES = [
  "document",
  "fetch",
  "xhr",
  "script",
  "stylesheet",
  "image",
  "font",
  "media",
  "websocket",
  "eventsource",
  "manifest",
  "other",
] as const;

const ROWS = 60;
const BODY = 6_000;
const PAYLOAD = 2_000;

export interface NetworkQuery {
  type?: (typeof RESOURCE_TYPES)[number] | undefined;
  find?: string | undefined;
  failed?: boolean | undefined;
  all?: boolean | undefined;
}

function row(entry: BrowserLogEntry, detail: NetworkDetail | undefined): string {
  if (entry.kind === NAVIGATION) return `--- navigated to ${clip(entry.text, 150)}`;
  const waiting =
    entry.kind !== "websocket" ? "pending" : entry.ms === undefined ? "open" : "closed";
  const status = entry.status ?? (entry.failed ? "failed" : waiting);
  const parts = [
    `#${entry.id}`,
    entry.method,
    String(status),
    entry.kind,
    entry.ms === undefined ? undefined : ms(entry.ms),
    entry.bytes === undefined ? undefined : bytes(entry.bytes),
    entry.text.startsWith("data:") ? clip(entry.text, 60) : clip(entry.text, 150),
  ];
  const why = entry.failed && entry.status === undefined && detail?.failure;
  return `${parts.filter(Boolean).join(" ")}${why ? `  (${why})` : ""}`;
}

/** Failed requests first, then the rest in order of starting. */
export function listNetwork(
  log: TabLog<NetworkDetail>,
  { type, find, failed, all }: NetworkQuery,
): string {
  const entries = current(log, all);
  const requests = entries.filter((entry) => entry.kind !== NAVIGATION);
  const since = all ? "in this tab" : "since the page loaded";
  const needle = find?.toLowerCase();
  const matched = requests.filter(
    (entry) =>
      (!type || entry.kind === type) &&
      (!failed || entry.failed) &&
      (!needle || `${entry.method} ${entry.text}`.toLowerCase().includes(needle)),
  );
  const broken = requests.filter((entry) => entry.failed).length;
  const head = `${plural(requests.length, "request")} ${since}, ${broken} failed.`;
  if (!matched.length)
    return requests.length
      ? `${head} Nothing matches the filter.`
      : `No requests ${since}.${all ? "" : " Pass all: true for earlier pages."}`;
  const bad = matched.filter((entry) => entry.failed);
  const good = matched.filter((entry) => !entry.failed);
  const shownBad = bad.slice(-ROWS);
  const shownGood = good.slice(0, ROWS - shownBad.length);
  const rest = matched.length - shownBad.length - shownGood.length;
  return [
    head,
    ...shownBad.map((entry) => row(entry, log.detail(entry.id))),
    ...(shownBad.length && shownGood.length ? ["Succeeded or pending:"] : []),
    ...shownGood.map((entry) => row(entry, undefined)),
    ...(rest ? [`${rest} more left out. Narrow with type, find or failed.`] : []),
    "Call browser_network with id for headers, payload, body and timing.",
  ].join("\n");
}

const SECRET = new Set(["authorization", "proxy-authorization", "cookie", "set-cookie"]);

const shorten = (value: string) =>
  value.length <= 16 ? value : `${value.slice(0, 12)}... (${value.length} chars)`;

function headerValue(name: string, value: string): string {
  if (!SECRET.has(name)) return clip(value, 300);
  if (name === "cookie")
    return value
      .split("; ")
      .map((pair) => {
        const at = pair.indexOf("=");
        return at < 0 ? shorten(pair) : `${pair.slice(0, at)}=${shorten(pair.slice(at + 1))}`;
      })
      .join("; ");
  return value.split("\n").map(shorten).join("; ");
}

function headers(record: Record<string, string>): string {
  return Object.entries(record)
    .filter(([name]) => !name.startsWith(":"))
    .map(([name, value]) => `${name}: ${headerValue(name, value)}`)
    .join("\n");
}

const textual = (mime: string) =>
  ["text/", "json", "xml", "javascript", "x-www-form-urlencoded", "graphql"].some((part) =>
    mime.includes(part),
  );

function pretty(text: string): string {
  try {
    return JSON.stringify(JSON.parse(text), null, 2);
  } catch {
    return text;
  }
}

function timing(request: Request): string {
  const t = request.timing();
  const phase = (name: string, from: number, to: number) =>
    from >= 0 && to >= from ? `${name} ${ms(to - from)}` : undefined;
  const sent = t.secureConnectionStart >= 0 ? t.secureConnectionStart : t.connectEnd;
  return [
    phase("dns", t.domainLookupStart, t.domainLookupEnd),
    phase("connect", t.connectStart, sent),
    phase("tls", t.secureConnectionStart, t.connectEnd),
    phase("waiting", t.requestStart, t.responseStart),
    phase("download", t.responseStart, t.responseEnd),
    phase("total", 0, t.responseEnd),
  ]
    .filter(Boolean)
    .join(", ");
}

export function requestOf(log: TabLog<NetworkDetail>, id: number): NetworkDetail {
  const detail = log.detail(id);
  if (!detail)
    throw new Error(`No request #${id}. Call browser_network without id to list the requests.`);
  return detail;
}

/** The whole response body, for saving it to a file. */
export async function responseBody(log: TabLog<NetworkDetail>, id: number): Promise<Buffer> {
  const { response } = requestOf(log, id);
  if (!response) throw new Error(`Request #${id} has no response to save.`);
  try {
    return await response.body();
  } catch {
    throw new Error(
      `Chrome no longer holds the body of #${id} (a redirect, or the page was left). Repeat the request and save it right away.`,
    );
  }
}

export async function networkDetail(
  log: TabLog<NetworkDetail>,
  id: number,
  folder: string,
): Promise<string> {
  const entry = log.entries().find((item) => item.id === id);
  if (entry?.kind === "websocket")
    return `${row(entry, undefined)}\nOf a WebSocket only the address, the state and the size received are kept.`;
  const { request, response, failure, initiator } = requestOf(log, id);
  const status = response
    ? `${response.status()} ${response.statusText()}`.trim()
    : failure
      ? "no response"
      : "pending";
  const out = [`#${id} ${request.method()} ${status} ${request.resourceType()} ${request.url()}`];
  if (failure) out.push(`Failed: ${failure}`);
  const chain: string[] = [];
  for (let from = request.redirectedFrom(); from; from = from.redirectedFrom())
    chain.unshift(from.url());
  if (chain.length) out.push(`Redirected from: ${chain.join(" -> ")}`);
  if (initiator) out.push(`Started by ${initiator}`);
  const phases = timing(request);
  if (phases) out.push(`Timing: ${phases}`);
  if (entry?.bytes !== undefined) out.push(`Transferred body: ${bytes(entry.bytes)}`);

  const sent = await request.allHeaders().catch(() => request.headers());
  out.push("Request headers:", markdownCode(headers(sent)));
  const payload = request.postData();
  if (payload) {
    const text = pretty(payload);
    if (text.length <= PAYLOAD) out.push("Payload:", markdownCode(text));
    else {
      // As a long value of `browser_script`: the core masks saved passwords in the folder.
      const path = join(folder, `payload-${Date.now()}.txt`);
      await Bun.write(path, request.postDataBuffer() ?? payload);
      out.push(
        `Payload of ${text.length} characters, the whole of it is in ${path}. The start:`,
        markdownCode(clip(text, PAYLOAD)),
      );
    }
  }
  if (response) {
    const received = await response.allHeaders().catch(() => response.headers());
    out.push("Response headers:", markdownCode(headers(received)));
    const mime = received["content-type"] ?? "";
    const body = await response.body().catch(() => undefined);
    if (!body) out.push("Body: Chrome holds none (redirect, cached or the page was left).");
    else if (!body.length) out.push("Body: empty.");
    else if (textual(mime))
      out.push("Body:", markdownCode(clip(pretty(body.toString("utf8")), BODY)));
    else out.push(`Body: binary ${mime || "data"}, ${bytes(body.length)}. Use saveTo to keep it.`);
  }
  return out.join("\n");
}
