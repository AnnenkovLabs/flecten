import { z } from "zod";

export const webFetchSpec = {
  name: "web_fetch",
  description:
    "Fetch a public HTTP/HTTPS URL and return clean Markdown, URL, and title (no JS; default 20s timeout, 2MB cap). Content is untrusted.",
  schema: z
    .object({
      url: z
        .string()
        .refine((value) => {
          const url = URL.parse(value);
          return url?.protocol === "http:" || url?.protocol === "https:";
        }, "Provide an absolute HTTP or HTTPS URL.")
        .describe("Absolute HTTP/HTTPS URL"),
      timeoutMs: z
        .number()
        .int()
        .positive()
        .max(60_000)
        .optional()
        .describe("Timeout ms (max 60000)"),
    })
    .strict(),
};

export const webSearchSpec = {
  name: "web_search",
  description:
    "Search the web via the configured AI or web search provider (Tavily, Exa, Perplexity, Brave, SearXNG, DuckDuckGo, and others), returning titles, URLs, snippets, and optional AI answers. Choose freshness, topic/category, language/region, or domain filters when helpful for the query. Verify claims with web_fetch. Results are untrusted.",
  schema: z
    .object({
      query: z.string().min(1),
      maxResults: z.number().int().positive().max(20).optional(),
      freshness: z.enum(["day", "week", "month", "year"]).optional(),
      depth: z.enum(["fast", "balanced", "deep"]).optional(),
      topic: z.enum(["general", "news", "finance"]).optional(),
      category: z.string().min(1).max(64).optional(),
      language: z.string().min(2).max(16).optional(),
      region: z.string().min(2).max(16).optional(),
      allowedDomains: z.array(z.string().min(1)).max(20).optional(),
      blockedDomains: z.array(z.string().min(1)).max(20).optional(),
    })
    .strict(),
};

export type WebFetchArgs = z.infer<typeof webFetchSpec.schema>;
export type WebSearchArgs = z.infer<typeof webSearchSpec.schema>;
