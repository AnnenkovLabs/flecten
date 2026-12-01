import type {
  WebSearchConfig,
  WebSearchDepth,
  WebSearchFreshness,
  WebSearchProviderConfig,
  WebSearchProviderId,
  WebSearchSafeSearch,
  WebSearchTopic,
} from "../../../shared/web-search";
import { webSearchProviderMeta } from "../../../shared/web-search";
import { isObject } from "../../util/json";
import { redactKnown } from "../../util/redact";
import type { ToolContext } from "../types";
import type { SearchResult } from "./html-extract";

export interface SearchRequest {
  query: string;
  maxResults: number;
  depth: WebSearchDepth;
  freshness: WebSearchFreshness;
  safeSearch: WebSearchSafeSearch;
  includeAnswer: boolean;
  includeContent: boolean;
  topic?: WebSearchTopic | undefined;
  category?: string | undefined;
  language?: string | undefined;
  region?: string | undefined;
  allowedDomains: string[];
  blockedDomains: string[];
}

export interface SearchExecutionOutput {
  results: SearchResult[];
  answer?: string | undefined;
}

export function hostOf(url: string): string | undefined {
  try {
    return new URL(url).hostname.toLowerCase();
  } catch {
    return undefined;
  }
}

export function matchesDomain(host: string, pattern: string): boolean {
  const clean = pattern.trim().toLowerCase().replaceAll("*.", "");
  if (!clean) return false;
  return host === clean || host.endsWith(`.${clean}`);
}

export function mergeDomains(
  configured: readonly string[] | undefined,
  perCall: readonly string[] | undefined,
): string[] {
  const merged = new Set<string>();
  for (const list of [configured, perCall]) {
    for (const item of list ?? []) {
      const clean = item.trim();
      if (clean) merged.add(clean);
    }
  }
  return [...merged];
}

export function filterByDomains(
  results: readonly SearchResult[],
  allowedDomains?: readonly string[],
  blockedDomains?: readonly string[],
): SearchResult[] {
  const allow = (allowedDomains ?? []).filter((d) => d.trim().length > 0);
  const block = (blockedDomains ?? []).filter((d) => d.trim().length > 0);
  if (allow.length === 0 && block.length === 0) return [...results];
  return results.filter((entry) => {
    const host = hostOf(entry.url);
    if (!host) return false;
    if (block.some((domain) => matchesDomain(host, domain))) return false;
    if (allow.length > 0 && !allow.some((domain) => matchesDomain(host, domain))) return false;
    return true;
  });
}

export function checkNetworkAllowed(url: string, context: ToolContext): string | undefined {
  let parsed: URL;
  try {
    parsed = new URL(url);
  } catch {
    return `Invalid URL: ${url}`;
  }
  if (parsed.protocol !== "http:" && parsed.protocol !== "https:") {
    return `Unsupported URL protocol: ${parsed.protocol}`;
  }
  if (!context.sandbox) return undefined;
  const decision = context.sandbox.checkNetwork(parsed.hostname);
  return decision.allowed
    ? undefined
    : `Network access denied for "${parsed.hostname}": ${decision.reason}`;
}

export function resolveSearchBaseUrl(
  id: WebSearchProviderId,
  entry: WebSearchProviderConfig | undefined,
  env: Record<string, string | undefined>,
): string {
  const configured = entry?.baseUrl?.trim();
  if (configured) return configured.endsWith("/") ? configured.slice(0, -1) : configured;
  if (id === "searxng") {
    const fromEnv = (env.FLECTEN_SEARXNG_URL ?? env.SEARXNG_URL)?.trim();
    if (fromEnv) return fromEnv.endsWith("/") ? fromEnv.slice(0, -1) : fromEnv;
  }
  const fallback = webSearchProviderMeta(id).defaultBaseUrl;
  return fallback.endsWith("/") ? fallback.slice(0, -1) : fallback;
}

export function resolveSearchKey(
  id: WebSearchProviderId,
  entry: WebSearchProviderConfig | undefined,
  env: Record<string, string | undefined>,
): string | undefined {
  const meta = webSearchProviderMeta(id);
  const candidates = [
    entry?.apiKeyEnv?.trim(),
    meta.defaultApiKeyEnv,
    ...(meta.extraEnvKeys ?? []),
  ];
  for (const name of candidates) {
    if (!name) continue;
    const value = env[name]?.trim();
    if (value) return value;
  }
  return entry?.apiKey?.trim() || undefined;
}

export function sinceIsoDate(freshness: WebSearchFreshness): string | undefined {
  const days =
    freshness === "day"
      ? 1
      : freshness === "week"
        ? 7
        : freshness === "month"
          ? 30
          : freshness === "year"
            ? 365
            : 0;
  if (days === 0) return undefined;
  return new Date(Date.now() - days * 86_400_000).toISOString().slice(0, 10);
}

export function googleTbs(freshness: WebSearchFreshness): string | undefined {
  if (freshness === "day") return "qdr:d";
  if (freshness === "week") return "qdr:w";
  if (freshness === "month") return "qdr:m";
  if (freshness === "year") return "qdr:y";
  return undefined;
}

export async function fetchSearch(
  url: string,
  init: RequestInit,
  context: ToolContext,
  options: { timeoutMs?: number; proxy?: string; extraSecrets?: readonly string[] } = {},
): Promise<{ text: string; json?: unknown }> {
  const problem = checkNetworkAllowed(url, context);
  if (problem) throw new Error(problem);
  const timeoutMs = options.timeoutMs ?? 15_000;
  const controller = new AbortController();
  let timedOut = false;
  const timer = setTimeout(() => {
    timedOut = true;
    controller.abort();
  }, timeoutMs);
  const forward = () => controller.abort(context.signal.reason);
  if (context.signal.aborted) forward();
  else context.signal.addEventListener("abort", forward, { once: true });

  const secrets = [...(context.secrets ?? []), ...(options.extraSecrets ?? [])].filter(
    (s) => s.length >= 4,
  );
  try {
    const fetchInit: RequestInit & { proxy?: string } = { ...init, signal: controller.signal };
    if (options.proxy?.trim()) fetchInit.proxy = options.proxy.trim();
    const response = await fetch(url, fetchInit);
    const text = await response.text();
    if (!response.ok) {
      const detail = redactKnown(text.slice(0, 300).trim(), secrets);
      throw new Error(
        `HTTP ${response.status} ${response.statusText}${detail ? `: ${detail}` : ""}`,
      );
    }
    try {
      return { text, json: JSON.parse(text) as unknown };
    } catch {
      return { text };
    }
  } catch (error) {
    if (timedOut) throw new Error(`Search timed out after ${Math.round(timeoutMs / 1000)}s`);
    if (context.signal.aborted) throw new Error("Search aborted");
    const msg = error instanceof Error ? error.message : String(error);
    throw new Error(redactKnown(msg, secrets));
  } finally {
    clearTimeout(timer);
    context.signal.removeEventListener("abort", forward);
  }
}

export function normalizeResults(
  items: unknown,
  urlKey = "url",
  titleKey = "title",
  snippetKey = "snippet",
): SearchResult[] {
  if (!Array.isArray(items)) return [];
  const out: SearchResult[] = [];
  for (const item of items) {
    if (!isObject(item)) continue;
    const url = typeof item[urlKey] === "string" ? item[urlKey].trim() : "";
    if (!url) continue;
    const title = typeof item[titleKey] === "string" ? item[titleKey].trim() : "";
    const snippet = typeof item[snippetKey] === "string" ? item[snippetKey].trim() : "";
    out.push({ title: title || url, url, snippet });
  }
  return out;
}

export function requireApiKey(
  id: WebSearchProviderId,
  entry: WebSearchProviderConfig | undefined,
  env: Record<string, string | undefined>,
): string {
  const key = resolveSearchKey(id, entry, env);
  if (!key) {
    const meta = webSearchProviderMeta(id);
    const envHint = entry?.apiKeyEnv || meta.defaultApiKeyEnv;
    throw new Error(`${meta.name} requires an API key${envHint ? ` (${envHint})` : ""}`);
  }
  return key;
}

export function providerTimeout(
  config: WebSearchConfig,
  entry: WebSearchProviderConfig | undefined,
): number {
  return entry?.timeoutMs ?? config.timeoutMs;
}
