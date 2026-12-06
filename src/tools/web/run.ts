import { isIP } from "node:net";
import type { ToolResult } from "../../core/types";
import { defineTool, type ToolContext } from "../types";
import type { SearchResult } from "./html-extract";
import { htmlToMarkdown } from "./markdown";
import { type WebFetchArgs, type WebSearchArgs, webFetchSpec, webSearchSpec } from "./schema";
import { executeWebSearch } from "./search-providers";

const TIMEOUT_MS = 20_000;
const MAX_BYTES = 2 * 1024 * 1024;
const MAX_REDIRECTS = 5;
const USER_AGENT = "Mozilla/5.0 (compatible; flecten/0.1)";

export type { SearchResult };

function message(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}
function failure(error: unknown, data?: Record<string, unknown>): ToolResult {
  return { ok: false, output: "", error: message(error), ...(data ? { data } : {}) };
}

function errorCodeOf(error: unknown): string | undefined {
  if (typeof error !== "object" || error === null) return undefined;
  const direct = (error as { code?: unknown }).code;
  if (typeof direct === "string" && direct.length > 0) return direct;
  const cause = (error as { cause?: unknown }).cause;
  if (typeof cause === "object" && cause !== null) {
    const nested = (cause as { code?: unknown }).code;
    if (typeof nested === "string" && nested.length > 0) return nested;
  }
  return undefined;
}

function isPrivateOrLocalIp(ip: string): boolean {
  const clean = ip.includes("%") ? ip.slice(0, ip.indexOf("%")) : ip;
  const version = isIP(clean);
  if (version === 4) {
    const parts = clean.split(".").map((n) => Number(n));
    const [a = -1, b = -1] = parts;
    return (
      a === 0 ||
      a === 10 ||
      a === 127 ||
      (a === 169 && b === 254) ||
      (a === 172 && b >= 16 && b <= 31) ||
      (a === 192 && b === 168) ||
      (a === 100 && b >= 64 && b <= 127) ||
      a >= 224
    );
  }
  if (version !== 6) return false;
  const lower = clean.toLowerCase();
  if (lower === "::" || lower === "::1") return true;
  if (lower.startsWith("::ffff:")) {
    const mapped = lower.slice(7);
    if (isIP(mapped) === 4) return isPrivateOrLocalIp(mapped);
    const hexParts = mapped.split(":");
    if (hexParts.length === 2) {
      const hi = Number.parseInt(hexParts[0] || "0", 16);
      const lo = Number.parseInt(hexParts[1] || "0", 16);
      if (Number.isInteger(hi) && Number.isInteger(lo)) {
        return isPrivateOrLocalIp(`${(hi >> 8) & 255}.${hi & 255}.${(lo >> 8) & 255}.${lo & 255}`);
      }
    }
  }
  const head = Number.parseInt(lower.split(":")[0] || "0", 16);
  return (head & 0xfe00) === 0xfc00 || (head & 0xffc0) === 0xfe80 || (head & 0xff00) === 0xff00;
}

type PageFailure = { error: string; data?: Record<string, unknown> };
type PageResult =
  | { url: string; status: number; contentType: string; body: string; truncated: boolean }
  | PageFailure;

async function checkTargetUrl(
  url: string,
  context: ToolContext,
  hop: number,
): Promise<PageFailure | undefined> {
  let parsed: URL;
  try {
    parsed = new URL(url);
  } catch {
    return { error: `Invalid URL: ${url}`, data: { errorKind: "invalid_args" } };
  }
  if (parsed.protocol !== "http:" && parsed.protocol !== "https:") {
    return {
      error: `Unsupported URL protocol: ${parsed.protocol}`,
      data: { errorKind: "invalid_args" },
    };
  }
  if (context.sandbox !== undefined) {
    const decision = context.sandbox.checkNetwork(parsed.hostname);
    if (!decision.allowed) {
      return {
        error: `Network access denied for "${parsed.hostname}": ${decision.reason}`,
        data: { errorKind: "sandbox" },
      };
    }
  }
  if (context.sandbox === undefined && hop === 0) return undefined;
  const host =
    parsed.hostname.startsWith("[") && parsed.hostname.endsWith("]")
      ? parsed.hostname.slice(1, -1).toLowerCase()
      : parsed.hostname.toLowerCase();
  if (host === "localhost" || host.endsWith(".localhost")) {
    return { error: `Blocked local hostname: ${parsed.hostname}`, data: { errorKind: "sandbox" } };
  }
  if (isIP(host) !== 0) {
    return isPrivateOrLocalIp(host)
      ? { error: `Blocked private or local address: ${host}`, data: { errorKind: "sandbox" } }
      : undefined;
  }
  try {
    // Loaded on first fetch: resolving the module at startup delays every launch for a tool most runs never call.
    const { lookup } = await import("node:dns/promises");
    const records = await lookup(host, { all: true });
    for (const record of records) {
      if (isPrivateOrLocalIp(record.address)) {
        return {
          error: `Blocked private or local address: ${record.address} (${parsed.hostname})`,
          data: { errorKind: "sandbox" },
        };
      }
    }
  } catch {
    return undefined;
  }
  return undefined;
}

async function cancelBody(response: Response): Promise<void> {
  try {
    await response.body?.cancel();
  } catch {}
}

async function readBody(
  response: Response,
  signal: AbortSignal,
): Promise<{ body: string; truncated: boolean }> {
  if (response.body === null) return { body: "", truncated: false };
  const reader = response.body.getReader();
  const chunks: Uint8Array[] = [];
  let bytes = 0;
  let truncated = false;
  try {
    while (true) {
      signal.throwIfAborted();
      const chunk = await reader.read();
      if (chunk.done) break;
      if (chunk.value.byteLength > MAX_BYTES - bytes) {
        chunks.push(chunk.value.subarray(0, MAX_BYTES - bytes));
        bytes = MAX_BYTES;
        truncated = true;
        await reader.cancel();
        break;
      }
      chunks.push(chunk.value);
      bytes += chunk.value.byteLength;
    }
  } finally {
    reader.releaseLock();
  }
  const merged = new Uint8Array(bytes);
  let offset = 0;
  for (const chunk of chunks) {
    merged.set(chunk, offset);
    offset += chunk.byteLength;
  }
  return { body: new TextDecoder().decode(merged), truncated };
}

async function fetchPage(
  url: string,
  context: ToolContext,
  timeoutMs = TIMEOUT_MS,
  rejectBinary = true,
): Promise<PageResult> {
  const controller = new AbortController();
  let timedOut = false;
  const timer = setTimeout(() => {
    timedOut = true;
    controller.abort();
  }, timeoutMs);
  const forward = () => controller.abort(context.signal.reason);
  if (context.signal.aborted) forward();
  else context.signal.addEventListener("abort", forward, { once: true });
  let currentUrl = url;
  try {
    for (let hop = 0; hop <= MAX_REDIRECTS; hop += 1) {
      const problem = await checkTargetUrl(currentUrl, context, hop);
      if (problem !== undefined) return problem;
      const response = await fetch(currentUrl, {
        signal: controller.signal,
        redirect: "manual",
        headers: {
          "user-agent": USER_AGENT,
          accept: "text/html,application/xhtml+xml,text/plain,application/json;q=0.9,*/*;q=0.5",
        },
      });
      if (
        response.status === 301 ||
        response.status === 302 ||
        response.status === 303 ||
        response.status === 307 ||
        response.status === 308
      ) {
        const location = response.headers.get("location");
        await cancelBody(response);
        if (!location) {
          return {
            error: `HTTP ${response.status} redirect missing Location for ${currentUrl}`,
            data: { status: response.status, errorKind: "client" },
          };
        }
        if (hop === MAX_REDIRECTS) {
          return {
            error: `Too many redirects (${MAX_REDIRECTS}) for ${url}`,
            data: { status: response.status, errorKind: "client" },
          };
        }
        currentUrl = new URL(location, currentUrl).toString();
        continue;
      }
      if (!response.ok) {
        await cancelBody(response);
        return {
          error: `HTTP ${response.status} ${response.statusText} for ${currentUrl}`,
          data: { status: response.status },
        };
      }
      const contentType = response.headers.get("content-type") ?? "";
      if (rejectBinary && unsupportedType(contentType)) {
        await cancelBody(response);
        return {
          error: `Unsupported content type ${contentType} for ${currentUrl}`,
          data: { status: response.status, errorKind: "client" },
        };
      }
      const body = await readBody(response, controller.signal);
      return {
        url: response.url || currentUrl,
        status: response.status,
        contentType,
        ...body,
      };
    }
    return {
      error: `Too many redirects (${MAX_REDIRECTS}) for ${url}`,
      data: { errorKind: "client" },
    };
  } catch (error) {
    if (timedOut) {
      return {
        error: `Fetch timed out after ${Math.round(timeoutMs / 1000)}s: ${currentUrl}`,
        data: { timedOut: true },
      };
    }
    if (context.signal.aborted) {
      return { error: `Fetch aborted: ${currentUrl}`, data: { aborted: true } };
    }
    const errorCode = errorCodeOf(error);
    return {
      error: message(error),
      data: errorCode ? { errorCode } : { errorKind: "transient" },
    };
  } finally {
    clearTimeout(timer);
    context.signal.removeEventListener("abort", forward);
  }
}

function unsupportedType(contentType: string): boolean {
  const type = contentType.toLowerCase();
  const binary = ["image/", "audio/", "video/"].some((prefix) => type.startsWith(prefix));
  return binary || type.includes("application/pdf") || type.includes("application/octet-stream");
}

export async function runWebFetch(args: WebFetchArgs, context: ToolContext): Promise<ToolResult> {
  const page = await fetchPage(args.url, context, args.timeoutMs ?? TIMEOUT_MS);
  if ("error" in page) return failure(page.error, page.data);
  const start = page.body.trimStart().toLowerCase();
  const isHtml =
    page.contentType.toLowerCase().includes("html") ||
    ["<!doctype html", "<html", "<head", "<body"].some((prefix) => start.startsWith(prefix));
  const extracted = isHtml
    ? (() => {
        const md = htmlToMarkdown(page.body, page.url);
        return { title: md.title, text: md.markdown };
      })()
    : { title: "", text: page.body.trim() };
  const output = [
    `Title: ${extracted.title.length > 0 ? extracted.title : "(untitled)"}`,
    `URL: ${page.url}`,
    `Content-Type: ${page.contentType || "unknown"}`,
    ...(page.truncated ? ["[response truncated at 2MB]"] : []),
    "",
    extracted.text,
  ].join("\n");
  return {
    ok: true,
    output,
    data: {
      kind: "web_fetch",
      url: args.url,
      finalUrl: page.url,
      title: extracted.title,
      status: page.status,
      contentType: page.contentType,
      bytes: Buffer.byteLength(page.body, "utf8"),
      truncated: page.truncated,
    },
  };
}

export async function runWebSearch(args: WebSearchArgs, context: ToolContext): Promise<ToolResult> {
  try {
    const execution = await executeWebSearch(args, context);
    const { results, answer, provider, fallbackFrom } = execution;
    if (results.length === 0 && !answer) {
      return {
        ok: true,
        output: "No search results.",
        data: { kind: "web_search", query: args.query, provider, results: [] },
      };
    }
    const header = fallbackFrom
      ? [`[Provider: ${provider} (fallback from ${fallbackFrom})]`, ""]
      : [];
    const summary = answer ? [`Summary (${provider}): ${answer}`, ""] : [];
    const lines = results.flatMap((result, index) => [
      `${index + 1}. ${result.title}`,
      `   ${result.url}`,
      ...(result.snippet.length > 0 ? [`   ${result.snippet}`] : []),
    ]);
    return {
      ok: true,
      output: [...header, ...summary, ...lines].join("\n"),
      data: {
        kind: "web_search",
        query: args.query,
        provider,
        ...(fallbackFrom ? { fallbackFrom } : {}),
        ...(answer ? { answer } : {}),
        results,
      },
    };
  } catch (error) {
    return failure(error);
  }
}

export const webFetchTool = defineTool({ ...webFetchSpec, execute: runWebFetch });
export const webSearchTool = defineTool({ ...webSearchSpec, execute: runWebSearch });
