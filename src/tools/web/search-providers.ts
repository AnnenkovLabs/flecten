import {
  WEB_SEARCH_PROVIDERS,
  type WebSearchConfig,
  type WebSearchProviderId,
  type WebSearchTestResult,
  webSearchProviderMeta,
} from "../../../shared/web-search";
import type { ToolContext } from "../types";
import type { SearchResult } from "./html-extract";
import { runAiSearchAdapter } from "./search-ai-adapters";
import {
  filterByDomains,
  mergeDomains,
  providerTimeout,
  resolveSearchBaseUrl,
  resolveSearchKey,
  type SearchExecutionOutput,
  type SearchRequest,
} from "./search-http";
import { runWebSearchAdapter } from "./search-web-adapters";

export { filterByDomains, type SearchResult };

const AI_IDS = new Set<WebSearchProviderId>([
  "tavily",
  "exa",
  "perplexity",
  "linkup",
  "parallel",
  "you",
  "firecrawl",
  "jina",
  "kagi",
  "valyu",
]);

function isReadyProvider(
  id: WebSearchProviderId,
  config: WebSearchConfig,
  env: Record<string, string | undefined>,
): boolean {
  const meta = webSearchProviderMeta(id);
  const entry = config.providers[id];
  if (meta.requiresBaseUrl && !resolveSearchBaseUrl(id, entry, env)) return false;
  if (meta.requiresEngineId && !(entry?.engineId?.trim() || env.GOOGLE_SEARCH_CX?.trim()))
    return false;
  if (meta.authMode === "required" && !resolveSearchKey(id, entry, env)) return false;
  return true;
}

async function runSingleProvider(
  id: WebSearchProviderId,
  req: SearchRequest,
  config: WebSearchConfig,
  context: ToolContext,
  env: Record<string, string | undefined>,
): Promise<SearchExecutionOutput> {
  const entry = config.providers[id];
  const timeoutMs = providerTimeout(config, entry);
  if (AI_IDS.has(id)) {
    return runAiSearchAdapter(
      id as Parameters<typeof runAiSearchAdapter>[0],
      req,
      entry,
      timeoutMs,
      context,
      env,
    );
  }
  return runWebSearchAdapter(
    id as Parameters<typeof runWebSearchAdapter>[0],
    req,
    entry,
    timeoutMs,
    context,
    env,
  );
}

function legacyProviderOrder(env: Record<string, string | undefined>): WebSearchProviderId[] {
  const order: WebSearchProviderId[] = [];
  if (env.TAVILY_API_KEY?.trim()) order.push("tavily");
  if (env.BRAVE_API_KEY?.trim()) order.push("brave");
  if ((env.FLECTEN_SEARXNG_URL ?? env.SEARXNG_URL)?.trim()) order.push("searxng");
  order.push("duckduckgo");
  return order;
}

export interface SearchExecutionResult extends SearchExecutionOutput {
  provider: WebSearchProviderId;
  fallbackFrom?: WebSearchProviderId | undefined;
}

export interface SearchArgsInput {
  query: string;
  maxResults?: number | undefined;
  allowedDomains?: readonly string[] | undefined;
  blockedDomains?: readonly string[] | undefined;
  freshness?: "day" | "week" | "month" | "year" | undefined;
  depth?: "fast" | "balanced" | "deep" | undefined;
  topic?: "general" | "news" | "finance" | undefined;
  category?: string | undefined;
  language?: string | undefined;
  region?: string | undefined;
}

function requestForProvider(
  id: WebSearchProviderId,
  cfg: WebSearchConfig | undefined,
  args: SearchArgsInput,
): { req: SearchRequest; limit: number } {
  const entry = cfg?.providers[id];
  const cap = webSearchProviderMeta(id).options.maxResults?.max ?? 20;
  const limit = Math.min(
    cap,
    Math.max(1, args.maxResults ?? entry?.maxResults ?? cfg?.maxResults ?? 8),
  );
  const allowedDomains = mergeDomains(cfg?.allowedDomains, args.allowedDomains);
  const blockedDomains = mergeDomains(cfg?.blockedDomains, args.blockedDomains);
  const fetchLimit =
    allowedDomains.length > 0 || blockedDomains.length > 0
      ? Math.min(cap, Math.max(limit, 12))
      : limit;
  return {
    limit,
    req: {
      query: args.query,
      maxResults: fetchLimit,
      depth: args.depth ?? entry?.depth ?? cfg?.depth ?? "balanced",
      freshness: args.freshness ?? cfg?.freshness ?? "any",
      safeSearch: entry?.safeSearch ?? cfg?.safeSearch ?? "moderate",
      includeAnswer: entry?.includeAnswer ?? cfg?.includeAnswer ?? true,
      includeContent: entry?.includeContent ?? cfg?.includeContent ?? false,
      topic: args.topic ?? entry?.topic,
      category: args.category ?? entry?.category,
      language: args.language ?? cfg?.language,
      region: args.region ?? cfg?.region,
      allowedDomains,
      blockedDomains,
    },
  };
}

export async function executeWebSearch(
  args: SearchArgsInput,
  context: ToolContext,
): Promise<SearchExecutionResult> {
  const env = context.env ?? process.env;
  const cfg = context.webSearch;

  if (!cfg) {
    const candidates = legacyProviderOrder(env);
    let lastError: Error | undefined;
    for (const id of candidates) {
      try {
        const { req, limit } = requestForProvider(id, undefined, args);
        const output = await runSingleProvider(
          id,
          req,
          {
            provider: id,
            fallback: "duckduckgo",
            maxResults: limit,
            timeoutMs: 15_000,
            depth: "balanced",
            freshness: "any",
            safeSearch: "moderate",
            includeAnswer: true,
            includeContent: false,
            allowedDomains: [],
            blockedDomains: [],
            providers: {},
          },
          context,
          env,
        );
        return {
          provider: id,
          answer: output.answer,
          results: filterByDomains(output.results, req.allowedDomains, req.blockedDomains).slice(
            0,
            limit,
          ),
        };
      } catch (error) {
        lastError = error instanceof Error ? error : new Error(String(error));
      }
    }
    throw lastError ?? new Error("Web search failed");
  }

  const candidates: WebSearchProviderId[] = [cfg.provider];
  if (cfg.fallback === "auto") {
    for (const meta of WEB_SEARCH_PROVIDERS) {
      if (
        meta.id !== cfg.provider &&
        meta.id !== "duckduckgo" &&
        isReadyProvider(meta.id, cfg, env)
      ) {
        candidates.push(meta.id);
      }
    }
    if (!candidates.includes("duckduckgo")) candidates.push("duckduckgo");
  } else if (cfg.fallback === "duckduckgo" && cfg.provider !== "duckduckgo") {
    candidates.push("duckduckgo");
  }

  let primaryError: Error | undefined;
  for (let i = 0; i < candidates.length; i++) {
    const id = candidates[i];
    if (!id) continue;
    try {
      const { req, limit } = requestForProvider(id, cfg, args);
      const output = await runSingleProvider(id, req, cfg, context, env);
      const filtered = filterByDomains(
        output.results,
        req.allowedDomains,
        req.blockedDomains,
      ).slice(0, limit);
      return {
        provider: id,
        ...(i > 0 ? { fallbackFrom: cfg.provider } : {}),
        answer: output.answer,
        results: filtered,
      };
    } catch (error) {
      if (i === 0) primaryError = error instanceof Error ? error : new Error(String(error));
    }
  }
  throw primaryError ?? new Error("Web search failed");
}

/** Backwards-compatible helper preserved for unit tests and direct callers. */
export async function searchConfiguredProvider(
  query: string,
  maxResults: number,
  context: ToolContext,
): Promise<SearchResult[] | undefined> {
  const env = context.env ?? process.env;
  const order = legacyProviderOrder(env).filter((id) => id !== "duckduckgo");
  for (const id of order) {
    try {
      const res = await runSingleProvider(
        id,
        {
          query,
          maxResults,
          depth: "balanced",
          freshness: "any",
          safeSearch: "moderate",
          includeAnswer: true,
          includeContent: false,
          allowedDomains: [],
          blockedDomains: [],
        },
        {
          provider: id,
          fallback: "none",
          maxResults,
          timeoutMs: 15_000,
          depth: "balanced",
          freshness: "any",
          safeSearch: "moderate",
          includeAnswer: true,
          includeContent: false,
          allowedDomains: [],
          blockedDomains: [],
          providers: {},
        },
        context,
        env,
      );
      return res.results;
    } catch {
      // Try the next legacy provider candidate.
    }
  }
  return undefined;
}

export async function testWebSearchProvider(
  providerId: WebSearchProviderId,
  config: WebSearchConfig,
  query: string,
  context: ToolContext,
): Promise<WebSearchTestResult> {
  const startedAt = Date.now();
  const env = context.env ?? process.env;
  try {
    const { req } = requestForProvider(providerId, config, { query, maxResults: 5 });
    const output = await runSingleProvider(providerId, req, config, context, env);
    const results = filterByDomains(output.results, req.allowedDomains, req.blockedDomains).slice(
      0,
      5,
    );
    return {
      ok: true,
      provider: providerId,
      message: `${webSearchProviderMeta(providerId).name}: ${results.length} results`,
      latencyMs: Date.now() - startedAt,
      count: results.length,
      ...(output.answer ? { answer: output.answer.slice(0, 400) } : {}),
      results,
    };
  } catch (error) {
    return {
      ok: false,
      provider: providerId,
      message: error instanceof Error ? error.message : String(error),
      latencyMs: Date.now() - startedAt,
      count: 0,
    };
  }
}
