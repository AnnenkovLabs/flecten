import { z } from "zod";

export const WEB_SEARCH_PROVIDER_IDS = [
  // AI search providers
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
  // Classic & privacy web search providers
  "brave",
  "serper",
  "serpapi",
  "google-cse",
  "bing",
  "mojeek",
  "searxng",
  "duckduckgo",
  "custom",
] as const;

export type WebSearchProviderId = (typeof WEB_SEARCH_PROVIDER_IDS)[number];
export type WebSearchCategory = "ai" | "web";
export type WebSearchDepth = "fast" | "balanced" | "deep";
export type WebSearchFreshness = "any" | "day" | "week" | "month" | "year";
export type WebSearchSafeSearch = "off" | "moderate" | "strict";
export type WebSearchFallback = "duckduckgo" | "auto" | "none";
export type WebSearchTopic = "general" | "news" | "finance";
export type WebSearchProviderKeySource = "env" | "stored" | "none";

export const WebSearchProviderIdSchema = z.enum(WEB_SEARCH_PROVIDER_IDS);
export const WebSearchDepthSchema = z.enum(["fast", "balanced", "deep"]);
export const WebSearchFreshnessSchema = z.enum(["any", "day", "week", "month", "year"]);
export const WebSearchSafeSearchSchema = z.enum(["off", "moderate", "strict"]);
export const WebSearchFallbackSchema = z.enum(["duckduckgo", "auto", "none"]);
export const WebSearchTopicSchema = z.enum(["general", "news", "finance"]);

export const WebSearchProviderConfigSchema = z
  .object({
    baseUrl: z.string().min(1).optional(),
    apiKey: z.string().min(1).optional(),
    apiKeyEnv: z.string().min(1).optional(),
    proxy: z.string().min(1).optional(),
    headers: z.record(z.string(), z.string()).default({}),
    timeoutMs: z.number().int().min(1_000).max(120_000).optional(),
    maxResults: z.number().int().min(1).max(20).optional(),
    depth: WebSearchDepthSchema.optional(),
    safeSearch: WebSearchSafeSearchSchema.optional(),
    includeAnswer: z.boolean().optional(),
    includeContent: z.boolean().optional(),
    engineId: z.string().min(1).optional(),
    model: z.string().min(1).optional(),
    mode: z.string().min(1).optional(),
    topic: WebSearchTopicSchema.optional(),
    category: z.string().min(1).optional(),
    engine: z.string().min(1).optional(),
    method: z.enum(["GET", "POST"]).optional(),
    queryParam: z.string().min(1).optional(),
  })
  .strict();

export type WebSearchProviderConfig = z.infer<typeof WebSearchProviderConfigSchema>;

export const WebSearchConfigSchema = z
  .object({
    provider: WebSearchProviderIdSchema.default("duckduckgo"),
    fallback: WebSearchFallbackSchema.default("duckduckgo"),
    maxResults: z.number().int().min(1).max(20).default(8),
    timeoutMs: z.number().int().min(1_000).max(120_000).default(15_000),
    depth: WebSearchDepthSchema.default("balanced"),
    freshness: WebSearchFreshnessSchema.default("any"),
    safeSearch: WebSearchSafeSearchSchema.default("moderate"),
    includeAnswer: z.boolean().default(true),
    includeContent: z.boolean().default(false),
    language: z.string().min(1).max(16).optional(),
    region: z.string().min(1).max(16).optional(),
    allowedDomains: z.array(z.string().min(1)).max(50).default([]),
    blockedDomains: z.array(z.string().min(1)).max(50).default([]),
    providers: z
      .partialRecord(WebSearchProviderIdSchema, WebSearchProviderConfigSchema)
      .default({}),
  })
  .strict();

export type WebSearchConfig = z.infer<typeof WebSearchConfigSchema>;

export interface WebSearchProviderOptionsSpec {
  maxResults?: { max: number };
  depth?: readonly WebSearchDepth[];
  safeSearch?: "tri" | "binary";
  includeAnswer?: "ai" | "answerBox";
  includeContent?: "markdown" | "text" | "excerpts" | "snippets";
  mode?: "exa" | "perplexity" | "linkup" | "parallel" | "kagi" | "valyu";
  engine?: "serpapi" | "searxng";
}

export type WebSearchAgentHint = "freshness" | "domainFilter";

export interface WebSearchProviderMeta {
  id: WebSearchProviderId;
  name: string;
  shortName: string;
  category: WebSearchCategory;
  defaultBaseUrl: string;
  defaultApiKeyEnv?: string;
  extraEnvKeys?: readonly string[];
  authMode: "required" | "optional" | "none";
  requiresBaseUrl?: boolean;
  requiresEngineId?: boolean;
  options: WebSearchProviderOptionsSpec;
  agentHints: readonly WebSearchAgentHint[];
}

export const WEB_SEARCH_PROVIDERS: readonly WebSearchProviderMeta[] = [
  {
    id: "tavily",
    name: "Tavily",
    shortName: "TV",
    category: "ai",
    defaultBaseUrl: "https://api.tavily.com",
    defaultApiKeyEnv: "TAVILY_API_KEY",
    authMode: "required",
    options: {
      maxResults: { max: 20 },
      depth: ["fast", "balanced", "deep"],
      includeAnswer: "ai",
      includeContent: "markdown",
    },
    agentHints: ["freshness", "domainFilter"],
  },
  {
    id: "exa",
    name: "Exa",
    shortName: "EX",
    category: "ai",
    defaultBaseUrl: "https://api.exa.ai",
    defaultApiKeyEnv: "EXA_API_KEY",
    authMode: "required",
    options: { maxResults: { max: 20 }, mode: "exa", includeContent: "text" },
    agentHints: ["freshness", "domainFilter"],
  },
  {
    id: "perplexity",
    name: "Perplexity",
    shortName: "PX",
    category: "ai",
    defaultBaseUrl: "https://api.perplexity.ai",
    defaultApiKeyEnv: "PERPLEXITY_API_KEY",
    authMode: "required",
    options: { maxResults: { max: 20 }, mode: "perplexity" },
    agentHints: ["freshness", "domainFilter"],
  },
  {
    id: "linkup",
    name: "Linkup",
    shortName: "LK",
    category: "ai",
    defaultBaseUrl: "https://api.linkup.so",
    defaultApiKeyEnv: "LINKUP_API_KEY",
    authMode: "required",
    options: { mode: "linkup", depth: ["balanced", "deep"] },
    agentHints: ["freshness", "domainFilter"],
  },
  {
    id: "parallel",
    name: "Parallel",
    shortName: "PL",
    category: "ai",
    defaultBaseUrl: "https://api.parallel.ai",
    defaultApiKeyEnv: "PARALLEL_API_KEY",
    authMode: "required",
    options: { maxResults: { max: 20 }, mode: "parallel", includeContent: "excerpts" },
    agentHints: ["freshness", "domainFilter"],
  },
  {
    id: "you",
    name: "You.com",
    shortName: "YU",
    category: "ai",
    defaultBaseUrl: "https://ydc-index.io",
    defaultApiKeyEnv: "YOU_API_KEY",
    extraEnvKeys: ["YDC_API_KEY"],
    authMode: "required",
    options: { maxResults: { max: 20 }, safeSearch: "tri" },
    agentHints: ["freshness"],
  },
  {
    id: "firecrawl",
    name: "Firecrawl",
    shortName: "FC",
    category: "ai",
    defaultBaseUrl: "https://api.firecrawl.dev",
    defaultApiKeyEnv: "FIRECRAWL_API_KEY",
    authMode: "required",
    options: { maxResults: { max: 20 }, includeContent: "markdown" },
    agentHints: ["freshness"],
  },
  {
    id: "jina",
    name: "Jina Search",
    shortName: "JN",
    category: "ai",
    defaultBaseUrl: "https://s.jina.ai",
    defaultApiKeyEnv: "JINA_API_KEY",
    authMode: "optional",
    options: { maxResults: { max: 20 }, includeContent: "markdown" },
    agentHints: [],
  },
  {
    id: "kagi",
    name: "Kagi",
    shortName: "KG",
    category: "ai",
    defaultBaseUrl: "https://kagi.com",
    defaultApiKeyEnv: "KAGI_API_KEY",
    authMode: "required",
    options: { maxResults: { max: 20 }, mode: "kagi" },
    agentHints: [],
  },
  {
    id: "valyu",
    name: "Valyu",
    shortName: "VL",
    category: "ai",
    defaultBaseUrl: "https://api.valyu.ai",
    defaultApiKeyEnv: "VALYU_API_KEY",
    authMode: "required",
    options: { maxResults: { max: 20 }, mode: "valyu" },
    agentHints: ["freshness", "domainFilter"],
  },
  {
    id: "brave",
    name: "Brave Search",
    shortName: "BR",
    category: "web",
    defaultBaseUrl: "https://api.search.brave.com",
    defaultApiKeyEnv: "BRAVE_API_KEY",
    authMode: "required",
    options: { maxResults: { max: 20 }, safeSearch: "tri", includeContent: "snippets" },
    agentHints: ["freshness"],
  },
  {
    id: "serper",
    name: "Serper (Google)",
    shortName: "SP",
    category: "web",
    defaultBaseUrl: "https://google.serper.dev",
    defaultApiKeyEnv: "SERPER_API_KEY",
    authMode: "required",
    options: { maxResults: { max: 20 }, includeAnswer: "answerBox" },
    agentHints: ["freshness"],
  },
  {
    id: "serpapi",
    name: "SerpApi",
    shortName: "SA",
    category: "web",
    defaultBaseUrl: "https://serpapi.com",
    defaultApiKeyEnv: "SERPAPI_API_KEY",
    authMode: "required",
    options: {
      maxResults: { max: 20 },
      engine: "serpapi",
      safeSearch: "tri",
      includeAnswer: "answerBox",
    },
    agentHints: ["freshness"],
  },
  {
    id: "google-cse",
    name: "Google Custom Search",
    shortName: "GC",
    category: "web",
    defaultBaseUrl: "https://www.googleapis.com",
    defaultApiKeyEnv: "GOOGLE_SEARCH_API_KEY",
    extraEnvKeys: ["GOOGLE_API_KEY"],
    authMode: "required",
    requiresEngineId: true,
    options: { maxResults: { max: 10 }, safeSearch: "binary" },
    agentHints: ["freshness"],
  },
  {
    id: "bing",
    name: "Bing Web Search",
    shortName: "BG",
    category: "web",
    defaultBaseUrl: "https://api.bing.microsoft.com",
    defaultApiKeyEnv: "BING_SEARCH_API_KEY",
    extraEnvKeys: ["BING_API_KEY"],
    authMode: "required",
    options: { maxResults: { max: 20 }, safeSearch: "tri" },
    agentHints: ["freshness"],
  },
  {
    id: "mojeek",
    name: "Mojeek",
    shortName: "MJ",
    category: "web",
    defaultBaseUrl: "https://api.mojeek.com",
    defaultApiKeyEnv: "MOJEEK_API_KEY",
    authMode: "required",
    options: { maxResults: { max: 20 }, safeSearch: "binary" },
    agentHints: [],
  },
  {
    id: "searxng",
    name: "SearXNG",
    shortName: "SX",
    category: "web",
    defaultBaseUrl: "",
    defaultApiKeyEnv: "SEARXNG_API_KEY",
    authMode: "optional",
    requiresBaseUrl: true,
    options: { maxResults: { max: 20 }, engine: "searxng", safeSearch: "tri" },
    agentHints: ["freshness"],
  },
  {
    id: "duckduckgo",
    name: "DuckDuckGo",
    shortName: "DD",
    category: "web",
    defaultBaseUrl: "https://html.duckduckgo.com/html/",
    authMode: "none",
    options: { maxResults: { max: 20 }, safeSearch: "tri" },
    agentHints: ["freshness"],
  },
  {
    id: "custom",
    name: "Custom Endpoint",
    shortName: "CU",
    category: "web",
    defaultBaseUrl: "",
    defaultApiKeyEnv: "WEB_SEARCH_API_KEY",
    authMode: "optional",
    requiresBaseUrl: true,
    options: { maxResults: { max: 20 } },
    agentHints: [],
  },
];

export const WEB_SEARCH_SECRET_PREFIX = "web-search:";

export function webSearchSecretKey(id: WebSearchProviderId): string {
  return `${WEB_SEARCH_SECRET_PREFIX}${id}`;
}

export function webSearchProviderMeta(id: WebSearchProviderId): WebSearchProviderMeta {
  const found = WEB_SEARCH_PROVIDERS.find((entry) => entry.id === id);
  if (!found) throw new Error(`Unknown web search provider: ${id}`);
  return found;
}

export function defaultWebSearchConfig(): WebSearchConfig {
  return WebSearchConfigSchema.parse({});
}

export interface WebSearchProviderInfo {
  id: WebSearchProviderId;
  name: string;
  category: WebSearchCategory;
  apiKeySet: boolean;
  keySource: WebSearchProviderKeySource;
  envConfigured?: string;
  headersCount: number;
  configured: boolean;
  active: boolean;
}

export interface WebSearchTestResult {
  ok: boolean;
  provider: WebSearchProviderId;
  message: string;
  latencyMs: number;
  count: number;
  answer?: string;
  results?: Array<{ title: string; url: string; snippet: string }>;
}
