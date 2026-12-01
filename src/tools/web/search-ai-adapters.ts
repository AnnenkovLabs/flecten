import type { WebSearchProviderConfig, WebSearchProviderId } from "../../../shared/web-search";
import { isObject } from "../../util/json";
import type { ToolContext } from "../types";
import type { SearchResult } from "./html-extract";
import {
  fetchSearch,
  normalizeResults,
  requireApiKey,
  resolveSearchBaseUrl,
  resolveSearchKey,
  type SearchExecutionOutput,
  type SearchRequest,
  sinceIsoDate,
} from "./search-http";

function str(record: Record<string, unknown>, ...keys: string[]): string {
  for (const key of keys) {
    const val = record[key];
    if (typeof val === "string" && val.trim()) return val.trim();
  }
  return "";
}

function joinSnippets(value: unknown): string {
  if (!Array.isArray(value)) return "";
  return value
    .filter((item): item is string => typeof item === "string" && item.trim().length > 0)
    .join(" ... ");
}

function firstText(items: unknown): string {
  if (!Array.isArray(items)) return "";
  for (const item of items) {
    if (typeof item === "string" && item.trim()) return item.trim();
    if (isObject(item) && typeof item.text === "string" && item.text.trim())
      return item.text.trim();
  }
  return "";
}

export async function runAiSearchAdapter(
  id: Extract<
    WebSearchProviderId,
    | "tavily"
    | "exa"
    | "perplexity"
    | "linkup"
    | "parallel"
    | "you"
    | "firecrawl"
    | "jina"
    | "kagi"
    | "valyu"
  >,
  req: SearchRequest,
  entry: WebSearchProviderConfig | undefined,
  timeoutMs: number,
  context: ToolContext,
  env: Record<string, string | undefined>,
): Promise<SearchExecutionOutput> {
  const base = resolveSearchBaseUrl(id, entry, env);
  const headers = entry?.headers ?? {};
  const proxy = entry?.proxy;
  const fetchOpts = (key?: string) => ({
    timeoutMs,
    ...(proxy ? { proxy } : {}),
    ...(key ? { extraSecrets: [key] } : {}),
  });

  if (id === "tavily") {
    const key = requireApiKey(id, entry, env);
    const depth = req.depth === "deep" ? "advanced" : req.depth === "fast" ? "fast" : "basic";
    const { json } = await fetchSearch(
      `${base}/search`,
      {
        method: "POST",
        headers: { "content-type": "application/json", authorization: `Bearer ${key}`, ...headers },
        body: JSON.stringify({
          query: req.query,
          max_results: req.maxResults,
          search_depth: depth,
          topic: req.topic ?? entry?.topic ?? "general",
          include_answer: req.includeAnswer,
          include_raw_content: req.includeContent,
          ...(req.freshness !== "any" ? { time_range: req.freshness } : {}),
          ...(req.allowedDomains.length ? { include_domains: req.allowedDomains } : {}),
          ...(req.blockedDomains.length ? { exclude_domains: req.blockedDomains } : {}),
        }),
      },
      context,
      fetchOpts(key),
    );
    const data = isObject(json) ? json : {};
    return {
      results: normalizeResults(data.results, "url", "title", "content"),
      answer:
        typeof data.answer === "string" && data.answer.trim() ? data.answer.trim() : undefined,
    };
  }

  if (id === "exa") {
    const key = requireApiKey(id, entry, env);
    const exaType =
      entry?.mode || (req.depth === "deep" ? "deep" : req.depth === "fast" ? "fast" : "auto");
    const startPublishedDate = sinceIsoDate(req.freshness);
    const { json } = await fetchSearch(
      `${base}/search`,
      {
        method: "POST",
        headers: { "content-type": "application/json", "x-api-key": key, ...headers },
        body: JSON.stringify({
          query: req.query,
          numResults: req.maxResults,
          type: exaType,
          ...((req.category ?? entry?.category)
            ? { category: req.category ?? entry?.category }
            : {}),
          ...(req.allowedDomains.length ? { includeDomains: req.allowedDomains } : {}),
          ...(req.blockedDomains.length ? { excludeDomains: req.blockedDomains } : {}),
          ...(startPublishedDate ? { startPublishedDate } : {}),
          contents: req.includeContent ? { text: true, highlights: true } : { highlights: true },
        }),
      },
      context,
      fetchOpts(key),
    );
    const list = isObject(json) && Array.isArray(json.results) ? json.results : [];
    const results: SearchResult[] = list
      .filter(isObject)
      .map((item) => ({
        title: str(item, "title") || str(item, "url"),
        url: str(item, "url"),
        snippet: str(item, "summary", "text") || joinSnippets(item.highlights),
      }))
      .filter((item) => item.url.length > 0);
    return { results };
  }

  if (id === "perplexity") {
    const key = requireApiKey(id, entry, env);
    const mode = entry?.mode === "sonar" ? "sonar" : "search";
    const domainFilter = [
      ...req.allowedDomains.slice(0, 10),
      ...req.blockedDomains.slice(0, 10).map((d) => `-${d}`),
    ];
    const recency =
      req.freshness === "day" ||
      req.freshness === "week" ||
      req.freshness === "month" ||
      req.freshness === "year"
        ? req.freshness
        : undefined;
    if (mode === "sonar") {
      const { json } = await fetchSearch(
        `${base}/chat/completions`,
        {
          method: "POST",
          headers: {
            "content-type": "application/json",
            authorization: `Bearer ${key}`,
            ...headers,
          },
          body: JSON.stringify({
            model: entry?.model?.trim() || "sonar",
            messages: [{ role: "user", content: req.query }],
            ...(domainFilter.length ? { search_domain_filter: domainFilter } : {}),
            ...(recency ? { search_recency_filter: recency } : {}),
          }),
        },
        context,
        fetchOpts(key),
      );
      const data = isObject(json) ? json : {};
      const choices = Array.isArray(data.choices) ? data.choices : [];
      const first = isObject(choices[0]) && isObject(choices[0].message) ? choices[0].message : {};
      const answer =
        typeof first.content === "string" && first.content.trim()
          ? first.content.trim()
          : undefined;
      let results = normalizeResults(data.search_results, "url", "title", "snippet");
      if (results.length === 0 && Array.isArray(data.citations)) {
        results = data.citations
          .filter((c): c is string => typeof c === "string" && c.trim().length > 0)
          .map((url) => ({ title: url, url, snippet: "" }));
      }
      return { results, answer };
    }
    const { json } = await fetchSearch(
      `${base}/search`,
      {
        method: "POST",
        headers: { "content-type": "application/json", authorization: `Bearer ${key}`, ...headers },
        body: JSON.stringify({
          query: req.query,
          max_results: req.maxResults,
          ...(req.region ? { country: req.region.toUpperCase() } : {}),
          ...(domainFilter.length ? { search_domain_filter: domainFilter } : {}),
          ...(recency ? { search_recency_filter: recency } : {}),
        }),
      },
      context,
      fetchOpts(key),
    );
    const list = isObject(json) ? json.results : [];
    return { results: normalizeResults(list, "url", "title", "snippet") };
  }

  if (id === "linkup") {
    const key = requireApiKey(id, entry, env);
    const outputType = entry?.mode === "searchResults" ? "searchResults" : "sourcedAnswer";
    const fromDate = sinceIsoDate(req.freshness);
    const { json } = await fetchSearch(
      `${base}/v1/search`,
      {
        method: "POST",
        headers: { "content-type": "application/json", authorization: `Bearer ${key}`, ...headers },
        body: JSON.stringify({
          q: req.query,
          depth: req.depth === "deep" ? "deep" : "standard",
          outputType,
          includeImages: false,
          ...(fromDate ? { fromDate } : {}),
          ...(req.allowedDomains.length ? { includeDomains: req.allowedDomains } : {}),
          ...(req.blockedDomains.length ? { excludeDomains: req.blockedDomains } : {}),
        }),
      },
      context,
      fetchOpts(key),
    );
    const data = isObject(json) ? json : {};
    const items = Array.isArray(data.results)
      ? data.results
      : Array.isArray(data.sources)
        ? data.sources
        : [];
    const results: SearchResult[] = items
      .filter(isObject)
      .map((item) => ({
        title: str(item, "name", "title") || str(item, "url"),
        url: str(item, "url"),
        snippet: str(item, "content", "snippet"),
      }))
      .filter((item) => item.url.length > 0);
    return {
      results,
      answer:
        typeof data.answer === "string" && data.answer.trim() ? data.answer.trim() : undefined,
    };
  }

  if (id === "parallel") {
    const key = requireApiKey(id, entry, env);
    const afterDate = sinceIsoDate(req.freshness);
    const mode =
      entry?.mode === "agentic" ? "agentic" : req.depth === "deep" ? "agentic" : "one-shot";
    const { json } = await fetchSearch(
      `${base}/v1beta/search`,
      {
        method: "POST",
        headers: {
          "content-type": "application/json",
          "x-api-key": key,
          "parallel-beta": "search-extract-2025-10-10",
          ...headers,
        },
        body: JSON.stringify({
          objective: req.query,
          search_queries: [req.query],
          max_results: req.maxResults,
          mode,
          excerpts: { max_chars_per_result: req.includeContent ? 4000 : 1200 },
          ...(req.allowedDomains.length || req.blockedDomains.length || afterDate
            ? {
                source_policy: {
                  ...(req.allowedDomains.length ? { include_domains: req.allowedDomains } : {}),
                  ...(req.blockedDomains.length ? { exclude_domains: req.blockedDomains } : {}),
                  ...(afterDate ? { after_date: afterDate } : {}),
                },
              }
            : {}),
        }),
      },
      context,
      fetchOpts(key),
    );
    const list = isObject(json) && Array.isArray(json.results) ? json.results : [];
    const results: SearchResult[] = list
      .filter(isObject)
      .map((item) => ({
        title: str(item, "title") || str(item, "url"),
        url: str(item, "url"),
        snippet: firstText(item.excerpts) || str(item, "snippet", "content"),
      }))
      .filter((item) => item.url.length > 0);
    return { results };
  }

  if (id === "you") {
    const key = requireApiKey(id, entry, env);
    const params = new URLSearchParams({
      query: req.query,
      count: String(req.maxResults),
      safesearch: req.safeSearch,
    });
    if (req.freshness !== "any") params.set("freshness", req.freshness);
    if (req.region) params.set("country", req.region.toUpperCase());
    if (req.language) params.set("language", req.language);
    const { json } = await fetchSearch(
      `${base}/v1/search?${params.toString()}`,
      { headers: { accept: "application/json", "x-api-key": key, ...headers } },
      context,
      fetchOpts(key),
    );
    const data = isObject(json) ? json : {};
    const webList =
      isObject(data.results) && Array.isArray(data.results.web)
        ? data.results.web
        : Array.isArray(data.hits)
          ? data.hits
          : [];
    const results: SearchResult[] = webList
      .filter(isObject)
      .map((item) => ({
        title: str(item, "title") || str(item, "url"),
        url: str(item, "url"),
        snippet: joinSnippets(item.snippets) || str(item, "description", "snippet"),
      }))
      .filter((item) => item.url.length > 0);
    return { results };
  }

  if (id === "firecrawl") {
    const key = requireApiKey(id, entry, env);
    const tbsMap: Record<string, string> = {
      day: "qdr:d",
      week: "qdr:w",
      month: "qdr:m",
      year: "qdr:y",
    };
    const { json } = await fetchSearch(
      `${base}/v1/search`,
      {
        method: "POST",
        headers: { "content-type": "application/json", authorization: `Bearer ${key}`, ...headers },
        body: JSON.stringify({
          query: req.query,
          limit: req.maxResults,
          ...(req.language ? { lang: req.language } : {}),
          ...(req.region ? { country: req.region.toLowerCase() } : {}),
          ...(tbsMap[req.freshness] ? { tbs: tbsMap[req.freshness] } : {}),
          ...(req.includeContent ? { scrapeOptions: { formats: ["markdown"] } } : {}),
        }),
      },
      context,
      fetchOpts(key),
    );
    const list = isObject(json) && Array.isArray(json.data) ? json.data : [];
    const results: SearchResult[] = list
      .filter(isObject)
      .map((item) => ({
        title: str(item, "title") || str(item, "url"),
        url: str(item, "url"),
        snippet: str(item, "description", "markdown"),
      }))
      .filter((item) => item.url.length > 0);
    return { results };
  }

  if (id === "jina") {
    const key = resolveSearchKey(id, entry, env);
    const reqHeaders: Record<string, string> = {
      accept: "application/json",
      "content-type": "application/json",
      "x-respond-with": req.includeContent ? "markdown" : "no-content",
      ...headers,
    };
    if (key) reqHeaders.authorization = `Bearer ${key}`;
    const { json } = await fetchSearch(
      base,
      {
        method: "POST",
        headers: reqHeaders,
        body: JSON.stringify({ q: req.query, num: req.maxResults }),
      },
      context,
      fetchOpts(key),
    );
    const list = isObject(json) && Array.isArray(json.data) ? json.data : [];
    const results: SearchResult[] = list
      .filter(isObject)
      .map((item) => ({
        title: str(item, "title") || str(item, "url"),
        url: str(item, "url"),
        snippet: str(item, "description", "content"),
      }))
      .filter((item) => item.url.length > 0);
    return { results };
  }

  if (id === "kagi") {
    const key = requireApiKey(id, entry, env);
    if (entry?.mode === "fastgpt") {
      const { json } = await fetchSearch(
        `${base}/api/v0/fastgpt`,
        {
          method: "POST",
          headers: { "content-type": "application/json", authorization: `Bot ${key}`, ...headers },
          body: JSON.stringify({ query: req.query, web_search: true }),
        },
        context,
        fetchOpts(key),
      );
      const data = isObject(json) && isObject(json.data) ? json.data : {};
      const refs = Array.isArray(data.references) ? data.references : [];
      return {
        results: normalizeResults(refs, "url", "title", "snippet"),
        answer:
          typeof data.output === "string" && data.output.trim() ? data.output.trim() : undefined,
      };
    }
    const params = new URLSearchParams({ q: req.query, limit: String(req.maxResults) });
    const { json } = await fetchSearch(
      `${base}/api/v0/search?${params.toString()}`,
      { headers: { accept: "application/json", authorization: `Bot ${key}`, ...headers } },
      context,
      fetchOpts(key),
    );
    const items = isObject(json) && Array.isArray(json.data) ? json.data : [];
    const organic = items.filter(
      (item) => isObject(item) && (item.t === undefined || item.t === 0),
    );
    return { results: normalizeResults(organic, "url", "title", "snippet") };
  }

  // valyu
  const key = requireApiKey(id, entry, env);
  const startDate = sinceIsoDate(req.freshness);
  const { json } = await fetchSearch(
    `${base}/v1/search`,
    {
      method: "POST",
      headers: { "content-type": "application/json", "x-api-key": key, ...headers },
      body: JSON.stringify({
        query: req.query,
        search_type: entry?.mode === "web" || entry?.mode === "proprietary" ? entry.mode : "all",
        max_num_results: req.maxResults,
        ...(req.allowedDomains.length ? { included_sources: req.allowedDomains } : {}),
        ...(req.blockedDomains.length ? { excluded_sources: req.blockedDomains } : {}),
        ...(startDate ? { start_date: startDate } : {}),
      }),
    },
    context,
    fetchOpts(key),
  );
  const list = isObject(json) && Array.isArray(json.results) ? json.results : [];
  return { results: normalizeResults(list, "url", "title", "content") };
}
