import type { WebSearchProviderConfig, WebSearchProviderId } from "../../../shared/web-search";
import { isObject } from "../../util/json";
import type { ToolContext } from "../types";
import { parseSearchResults, type SearchResult } from "./html-extract";
import {
  fetchSearch,
  googleTbs,
  normalizeResults,
  requireApiKey,
  resolveSearchBaseUrl,
  resolveSearchKey,
  type SearchExecutionOutput,
  type SearchRequest,
} from "./search-http";

const USER_AGENT = "Mozilla/5.0 (compatible; flecten/0.1)";

function str(record: Record<string, unknown>, ...keys: string[]): string {
  for (const key of keys) {
    const val = record[key];
    if (typeof val === "string" && val.trim()) return val.trim();
  }
  return "";
}

function answerFromBox(box: unknown): string | undefined {
  if (!isObject(box)) return undefined;
  const text = str(box, "answer", "snippet", "result", "definition");
  return text || undefined;
}

function parseCustomResults(json: unknown): SearchResult[] {
  const candidates = Array.isArray(json)
    ? json
    : isObject(json)
      ? ([json.results, json.data, json.items, json.organic, json.organic_results].find(
          Array.isArray,
        ) ?? [])
      : [];
  return candidates
    .filter(isObject)
    .map((item) => ({
      title: str(item, "title", "name", "heading") || str(item, "url", "link", "href"),
      url: str(item, "url", "link", "href"),
      snippet: str(item, "snippet", "description", "content", "summary", "text"),
    }))
    .filter((item) => item.url.length > 0);
}

export async function runWebSearchAdapter(
  id: Extract<
    WebSearchProviderId,
    | "brave"
    | "serper"
    | "serpapi"
    | "google-cse"
    | "bing"
    | "mojeek"
    | "searxng"
    | "duckduckgo"
    | "custom"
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

  if (id === "brave") {
    const key = requireApiKey(id, entry, env);
    const params = new URLSearchParams({
      q: req.query,
      count: String(req.maxResults),
      safesearch: req.safeSearch,
      ...(req.includeContent ? { extra_snippets: "true" } : {}),
    });
    const freshMap: Record<string, string> = { day: "pd", week: "pw", month: "pm", year: "py" };
    const freshVal = freshMap[req.freshness];
    if (freshVal) params.set("freshness", freshVal);
    if (req.region) params.set("country", req.region.toUpperCase());
    if (req.language) params.set("search_lang", req.language);
    const { json } = await fetchSearch(
      `${base}/res/v1/web/search?${params.toString()}`,
      { headers: { accept: "application/json", "x-subscription-token": key, ...headers } },
      context,
      fetchOpts(key),
    );
    const list = isObject(json) && isObject(json.web) ? json.web.results : [];
    return { results: normalizeResults(list, "url", "title", "description") };
  }

  if (id === "serper") {
    const key = requireApiKey(id, entry, env);
    const tbs = googleTbs(req.freshness);
    const { json } = await fetchSearch(
      `${base}/search`,
      {
        method: "POST",
        headers: { "content-type": "application/json", "x-api-key": key, ...headers },
        body: JSON.stringify({
          q: req.query,
          num: req.maxResults,
          ...(req.region ? { gl: req.region.toLowerCase() } : {}),
          ...(req.language ? { hl: req.language } : {}),
          ...(tbs ? { tbs } : {}),
        }),
      },
      context,
      fetchOpts(key),
    );
    const data = isObject(json) ? json : {};
    return {
      results: normalizeResults(data.organic, "link", "title", "snippet"),
      answer: req.includeAnswer ? answerFromBox(data.answerBox) : undefined,
    };
  }

  if (id === "serpapi") {
    const key = requireApiKey(id, entry, env);
    const params = new URLSearchParams({
      engine: entry?.engine?.trim() || "google",
      q: req.query,
      num: String(req.maxResults),
      api_key: key,
    });
    if (req.region) params.set("gl", req.region.toLowerCase());
    if (req.language) params.set("hl", req.language);
    if (req.safeSearch !== "moderate")
      params.set("safe", req.safeSearch === "strict" ? "active" : "off");
    const tbs = googleTbs(req.freshness);
    if (tbs) params.set("tbs", tbs);
    const { json } = await fetchSearch(
      `${base}/search.json?${params.toString()}`,
      { headers: { accept: "application/json", ...headers } },
      context,
      fetchOpts(key),
    );
    const data = isObject(json) ? json : {};
    return {
      results: normalizeResults(data.organic_results, "link", "title", "snippet"),
      answer: req.includeAnswer ? answerFromBox(data.answer_box) : undefined,
    };
  }

  if (id === "google-cse") {
    const key = requireApiKey(id, entry, env);
    const cx = entry?.engineId?.trim() || env.GOOGLE_SEARCH_CX?.trim();
    if (!cx) throw new Error("Google Custom Search requires an Engine ID (cx)");
    const params = new URLSearchParams({
      key,
      cx,
      q: req.query,
      num: String(Math.min(10, Math.max(1, req.maxResults))),
      safe: req.safeSearch === "off" ? "off" : "active",
    });
    const dateMap: Record<string, string> = { day: "d1", week: "w1", month: "m1", year: "y1" };
    const dateVal = dateMap[req.freshness];
    if (dateVal) params.set("dateRestrict", dateVal);
    if (req.language) params.set("lr", `lang_${req.language.toLowerCase()}`);
    if (req.region) params.set("gl", req.region.toLowerCase());
    const { json } = await fetchSearch(
      `${base}/customsearch/v1?${params.toString()}`,
      { headers: { accept: "application/json", ...headers } },
      context,
      fetchOpts(key),
    );
    const list = isObject(json) ? json.items : [];
    return { results: normalizeResults(list, "link", "title", "snippet") };
  }

  if (id === "bing") {
    const key = requireApiKey(id, entry, env);
    const params = new URLSearchParams({
      q: req.query,
      count: String(req.maxResults),
      safeSearch:
        req.safeSearch === "strict" ? "Strict" : req.safeSearch === "off" ? "Off" : "Moderate",
    });
    const freshMap: Record<string, string> = { day: "Day", week: "Week", month: "Month" };
    const freshVal = freshMap[req.freshness];
    if (freshVal) params.set("freshness", freshVal);
    if (req.language && req.region)
      params.set("mkt", `${req.language.toLowerCase()}-${req.region.toUpperCase()}`);
    const { json } = await fetchSearch(
      `${base}/v7.0/search?${params.toString()}`,
      { headers: { accept: "application/json", "ocp-apim-subscription-key": key, ...headers } },
      context,
      fetchOpts(key),
    );
    const list = isObject(json) && isObject(json.webPages) ? json.webPages.value : [];
    return { results: normalizeResults(list, "url", "name", "snippet") };
  }

  if (id === "mojeek") {
    const key = requireApiKey(id, entry, env);
    const params = new URLSearchParams({
      fmt: "json",
      q: req.query,
      t: String(req.maxResults),
      safe: req.safeSearch === "off" ? "0" : "1",
      api_key: key,
    });
    if (req.language) params.set("lb", req.language);
    if (req.region) params.set("rb", req.region.toUpperCase());
    const { json } = await fetchSearch(
      `${base}/search?${params.toString()}`,
      { headers: { accept: "application/json", ...headers } },
      context,
      fetchOpts(key),
    );
    const list = isObject(json) && isObject(json.response) ? json.response.results : [];
    return { results: normalizeResults(list, "url", "title", "desc") };
  }

  if (id === "searxng") {
    if (!base) throw new Error("SearXNG requires a Base URL");
    const key = resolveSearchKey(id, entry, env);
    const params = new URLSearchParams({
      q: req.query,
      format: "json",
      safesearch: req.safeSearch === "strict" ? "2" : req.safeSearch === "moderate" ? "1" : "0",
    });
    if (req.freshness !== "any") params.set("time_range", req.freshness);
    if (req.language) params.set("language", req.language);
    const categories = (req.category ?? entry?.category)?.trim();
    if (categories) params.set("categories", categories);
    if (entry?.engine?.trim()) params.set("engines", entry.engine.trim());
    const reqHeaders: Record<string, string> = { accept: "application/json", ...headers };
    if (key) reqHeaders.authorization = `Bearer ${key}`;
    const { json } = await fetchSearch(
      `${base}/search?${params.toString()}`,
      { headers: reqHeaders },
      context,
      fetchOpts(key),
    );
    const list = isObject(json) ? json.results : [];
    return { results: normalizeResults(list, "url", "title", "content") };
  }

  if (id === "custom") {
    if (!base) throw new Error("Custom Endpoint requires a Base URL");
    const key = resolveSearchKey(id, entry, env);
    const method = entry?.method === "POST" ? "POST" : "GET";
    const queryParam = entry?.queryParam?.trim() || "q";
    const reqHeaders: Record<string, string> = { accept: "application/json", ...headers };
    if (key) reqHeaders.authorization = `Bearer ${key}`;
    if (method === "POST") {
      reqHeaders["content-type"] ??= "application/json";
      const { json } = await fetchSearch(
        base,
        {
          method: "POST",
          headers: reqHeaders,
          body: JSON.stringify({
            [queryParam]: req.query,
            query: req.query,
            maxResults: req.maxResults,
          }),
        },
        context,
        fetchOpts(key),
      );
      return { results: parseCustomResults(json) };
    }
    const target = new URL(base);
    target.searchParams.set(queryParam, req.query);
    target.searchParams.set("limit", String(req.maxResults));
    const { json } = await fetchSearch(
      target.toString(),
      { headers: reqHeaders },
      context,
      fetchOpts(key),
    );
    return { results: parseCustomResults(json) };
  }

  // duckduckgo
  const target = new URL(base || "https://html.duckduckgo.com/html/");
  target.searchParams.set("q", req.query);
  const ddgDf: Record<string, string> = { day: "d", week: "w", month: "m", year: "y" };
  const dfVal = ddgDf[req.freshness];
  if (dfVal) target.searchParams.set("df", dfVal);
  if (req.region && req.language)
    target.searchParams.set("kl", `${req.region.toLowerCase()}-${req.language.toLowerCase()}`);
  target.searchParams.set(
    "kp",
    req.safeSearch === "strict" ? "1" : req.safeSearch === "off" ? "-2" : "-1",
  );
  const { text } = await fetchSearch(
    target.toString(),
    { headers: { "user-agent": USER_AGENT, accept: "text/html,*/*;q=0.5", ...headers } },
    context,
    fetchOpts(),
  );
  return { results: parseSearchResults(text, Math.max(req.maxResults, 16)) };
}
