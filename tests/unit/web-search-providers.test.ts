import { afterAll, beforeAll, describe, expect, test } from "bun:test";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import {
  WEB_SEARCH_PROVIDER_IDS,
  WEB_SEARCH_PROVIDERS,
  type WebSearchConfig,
  WebSearchConfigSchema,
  type WebSearchProviderId,
  webSearchProviderMeta,
  webSearchSecretKey,
} from "../../shared/web-search";
import { configSecrets, mergeSecrets, SECRET_MASK, sanitize } from "../../src/app/provider-secrets";
import { runWebSearchTest } from "../../src/app/web-search-ops";
import { webSearchProviderViews } from "../../src/app/web-search-secrets";
import { defaultConfig } from "../../src/config/defaults";
import { loadConfig, saveConfig } from "../../src/config/load";
import { setSecretBackend } from "../../src/config/secrets";
import type { ToolContext } from "../../src/tools/types";
import { runWebSearch } from "../../src/tools/web/run";
import { executeWebSearch } from "../../src/tools/web/search-providers";

let server: ReturnType<typeof Bun.serve>;
let baseUrl = "";
const requests: Array<{ path: string; auth?: string | null; key?: string | null; body?: unknown }> =
  [];

beforeAll(() => {
  server = Bun.serve({
    port: 0,
    async fetch(req) {
      const url = new URL(req.url);
      const body = req.method === "POST" ? await req.json().catch(() => undefined) : undefined;
      requests.push({
        path: `${url.pathname}${url.search}`,
        auth: req.headers.get("authorization"),
        key:
          req.headers.get("x-api-key") ??
          req.headers.get("x-subscription-token") ??
          req.headers.get("ocp-apim-subscription-key"),
        body,
      });

      const prefix = url.pathname.split("/")[1] ?? "";
      if (prefix === "fail") return new Response("upstream error", { status: 502 });

      if (prefix === "tavily") {
        return Response.json({
          answer: "Tavily AI answer",
          results: [
            {
              title: "Tavily Hit",
              url: "https://docs.example.com/tavily",
              content: "Tavily snippet",
            },
          ],
        });
      }
      if (prefix === "exa") {
        return Response.json({
          results: [
            {
              title: "Exa Hit",
              url: "https://docs.example.com/exa",
              highlights: ["Exa highlight"],
            },
          ],
        });
      }
      if (prefix === "perplexity") {
        if (url.pathname.endsWith("/chat/completions")) {
          return Response.json({
            choices: [{ message: { content: "Sonar AI synthesis" } }],
            search_results: [
              {
                title: "Sonar Source",
                url: "https://docs.example.com/sonar",
                snippet: "Sonar snippet",
              },
            ],
          });
        }
        return Response.json({
          results: [
            {
              title: "Perplexity Search",
              url: "https://docs.example.com/px",
              snippet: "PX snippet",
            },
          ],
        });
      }
      if (prefix === "linkup") {
        return Response.json({
          answer: "Linkup sourced answer",
          results: [
            {
              name: "Linkup Source",
              url: "https://docs.example.com/linkup",
              content: "Linkup snippet",
            },
          ],
        });
      }
      if (prefix === "parallel") {
        return Response.json({
          results: [
            {
              title: "Parallel Hit",
              url: "https://docs.example.com/parallel",
              excerpts: ["Parallel excerpt"],
            },
          ],
        });
      }
      if (prefix === "you") {
        return Response.json({
          results: {
            web: [
              { title: "You Hit", url: "https://docs.example.com/you", snippets: ["You snippet"] },
            ],
          },
        });
      }
      if (prefix === "firecrawl") {
        return Response.json({
          data: [
            {
              title: "Firecrawl Hit",
              url: "https://docs.example.com/fc",
              description: "Firecrawl desc",
            },
          ],
        });
      }
      if (prefix === "jina") {
        return Response.json({
          data: [
            { title: "Jina Hit", url: "https://docs.example.com/jina", description: "Jina desc" },
          ],
        });
      }
      if (prefix === "kagi") {
        if (url.pathname.endsWith("/fastgpt")) {
          return Response.json({
            data: {
              output: "Kagi FastGPT answer",
              references: [
                { title: "Kagi Ref", url: "https://docs.example.com/kagi", snippet: "Kagi ref" },
              ],
            },
          });
        }
        return Response.json({
          data: [
            {
              t: 0,
              title: "Kagi Search",
              url: "https://docs.example.com/kagi-s",
              snippet: "Kagi organic",
            },
          ],
        });
      }
      if (prefix === "valyu") {
        return Response.json({
          results: [
            { title: "Valyu Hit", url: "https://docs.example.com/valyu", content: "Valyu snippet" },
          ],
        });
      }
      if (prefix === "brave") {
        return Response.json({
          web: {
            results: [
              {
                title: "Brave Hit",
                url: "https://docs.example.com/brave",
                description: "Brave desc",
              },
            ],
          },
        });
      }
      if (prefix === "serper") {
        return Response.json({
          answerBox: { answer: "Serper quick box" },
          organic: [
            {
              title: "Serper Hit",
              link: "https://docs.example.com/serper",
              snippet: "Serper snippet",
            },
          ],
        });
      }
      if (prefix === "serpapi") {
        return Response.json({
          answer_box: { snippet: "SerpApi box" },
          organic_results: [
            {
              title: "SerpApi Hit",
              link: "https://docs.example.com/serpapi",
              snippet: "SerpApi snippet",
            },
          ],
        });
      }
      if (prefix === "google-cse") {
        return Response.json({
          items: [
            {
              title: "Google CSE Hit",
              link: "https://docs.example.com/gcse",
              snippet: "GCSE snippet",
            },
          ],
        });
      }
      if (prefix === "bing") {
        return Response.json({
          webPages: {
            value: [
              { name: "Bing Hit", url: "https://docs.example.com/bing", snippet: "Bing snippet" },
            ],
          },
        });
      }
      if (prefix === "mojeek") {
        return Response.json({
          response: {
            results: [
              {
                title: "Mojeek Hit",
                url: "https://docs.example.com/mojeek",
                desc: "Mojeek snippet",
              },
            ],
          },
        });
      }
      if (prefix === "searxng") {
        return Response.json({
          results: [
            {
              title: "SearXNG Hit",
              url: "https://docs.example.com/searxng",
              content: "SearXNG snippet",
            },
          ],
        });
      }
      if (prefix === "duckduckgo") {
        return new Response(
          `<html><body><a class="result__a" href="https://duckduckgo.com/l/?uddg=https%3A%2F%2Fdocs.example.com%2Fddg">DDG Hit</a><a class="result__snippet">DDG snippet</a></body></html>`,
          { headers: { "content-type": "text/html" } },
        );
      }
      if (prefix === "custom") {
        return Response.json({
          items: [
            {
              title: "Custom Hit",
              link: "https://docs.example.com/custom",
              summary: "Custom summary",
            },
          ],
        });
      }
      return new Response("Not found", { status: 404 });
    },
  });
  baseUrl = `http://127.0.0.1:${server.port}`;
});

afterAll(() => {
  server.stop();
});

function toolContext(webSearch?: WebSearchConfig): ToolContext {
  return {
    sessionId: "test-session",
    cwd: process.cwd(),
    signal: new AbortController().signal,
    logDir: process.cwd(),
    limits: {
      maxOutputBytes: 50_000,
      maxOutputLines: 2000,
      bashTimeoutMs: 120_000,
      readLimitLines: 2000,
    },
    reads: { record() {}, isUnchanged: () => false } as never,
    env: {},
    ...(webSearch ? { webSearch } : {}),
  };
}

describe("19 web & AI search providers", () => {
  test("every catalog provider executes end-to-end against HTTP endpoints", async () => {
    for (const id of WEB_SEARCH_PROVIDER_IDS) {
      requests.length = 0;
      const ws = WebSearchConfigSchema.parse({
        provider: id,
        fallback: "none",
        providers: {
          [id]: {
            baseUrl: `${baseUrl}/${id}`,
            apiKey: id === "duckduckgo" ? undefined : `secret-${id}-key`,
            ...(id === "google-cse" ? { engineId: "cx-test-123" } : {}),
            ...(id === "perplexity" ? { mode: "sonar" } : {}),
            ...(id === "kagi" ? { mode: "fastgpt" } : {}),
            ...(id === "custom" ? { method: "POST", queryParam: "term" } : {}),
          },
        },
      });
      const result = await runWebSearch({ query: "flecten test" }, toolContext(ws));
      expect(result.ok).toBe(true);
      const data = result.data as {
        provider: WebSearchProviderId;
        results: Array<{ url: string }>;
        answer?: string;
      };
      expect(data.provider).toBe(id);
      expect(data.results.length).toBeGreaterThan(0);
      expect(data.results[0]?.url).toContain("https://docs.example.com/");
      if (id === "tavily" || id === "perplexity" || id === "linkup" || id === "kagi") {
        expect(data.answer).toBeTruthy();
      }
    }
  });

  test("fallback routes to another ready provider on auto or fails cleanly when fallback is none", async () => {
    const failNoFallback = WebSearchConfigSchema.parse({
      provider: "tavily",
      fallback: "none",
      providers: { tavily: { baseUrl: `${baseUrl}/fail`, apiKey: "tvly-bad" } },
    });
    const failed = await runWebSearch({ query: "test" }, toolContext(failNoFallback));
    expect(failed.ok).toBe(false);
    expect(failed.error).toContain("502");

    const autoFallback = WebSearchConfigSchema.parse({
      provider: "tavily",
      fallback: "auto",
      providers: {
        tavily: { baseUrl: `${baseUrl}/fail`, apiKey: "tvly-bad" },
        brave: { baseUrl: `${baseUrl}/brave`, apiKey: "brave-ok" },
      },
    });
    const res = await executeWebSearch({ query: "test" }, toolContext(autoFallback));
    expect(res.provider).toBe("brave");
    expect(res.fallbackFrom).toBe("tavily");
    expect(res.results[0]?.title).toBe("Brave Hit");
  });

  test("applies domain allow/block filtering and config secrets stay destination-bound and redacted", async () => {
    const dir = mkdtempSync(join(tmpdir(), "flecten-ws-secrets-"));
    setSecretBackend("file");
    try {
      const cfg = defaultConfig();
      cfg.webSearch = WebSearchConfigSchema.parse({
        provider: "exa",
        allowedDomains: ["docs.example.com"],
        providers: {
          exa: {
            baseUrl: `${baseUrl}/exa`,
            apiKey: "exa-super-secret-token-1234",
            headers: { Authorization: "Bearer custom-hdr-secret" },
          },
        },
      });
      await saveConfig(dir, cfg);
      const rawDisk = await Bun.file(join(dir, "flecten.config.json")).text();
      expect(rawDisk).not.toContain("exa-super-secret-token-1234");

      const loaded = await loadConfig(dir);
      expect(loaded.webSearch?.providers.exa?.apiKey).toBe("exa-super-secret-token-1234");
      expect(configSecrets(loaded)).toContain("exa-super-secret-token-1234");
      expect(configSecrets(loaded)).toContain("Bearer custom-hdr-secret");

      const view = webSearchProviderViews(loaded.webSearch);
      expect(JSON.stringify(view)).not.toContain("exa-super-secret-token-1234");
      expect(view.providers.find((p) => p.id === "exa")?.keySource).toBe("stored");

      const sanitized = sanitize(loaded);
      expect(sanitized.webSearch?.providers.exa?.apiKey).toBeUndefined();
      expect(sanitized.webSearch?.providers.exa?.headers?.Authorization).toBe(SECRET_MASK);

      const merged = mergeSecrets(sanitized, loaded, []);
      expect(merged.webSearch?.providers.exa?.apiKey).toBe("exa-super-secret-token-1234");

      const cleared = mergeSecrets(sanitized, loaded, [webSearchSecretKey("exa")]);
      expect(cleared.webSearch?.providers.exa?.apiKey).toBeUndefined();

      const testRes = await runWebSearchTest(
        { providerId: "exa", query: "test", config: sanitized.webSearch },
        loaded,
        dir,
      );
      expect(testRes.ok).toBe(true);
      expect(testRes.count).toBe(1);
    } finally {
      setSecretBackend(undefined);
      rmSync(dir, { recursive: true, force: true });
    }
  });

  test("applies per-provider options and agent per-query arguments independently", async () => {
    requests.length = 0;
    const cfg = WebSearchConfigSchema.parse({
      provider: "tavily",
      maxResults: 8,
      depth: "fast",
      includeAnswer: false,
      providers: {
        tavily: {
          baseUrl: `${baseUrl}/tavily`,
          apiKey: "tvly-per-provider",
          maxResults: 4,
          depth: "deep",
          includeAnswer: true,
          includeContent: true,
        },
        exa: { baseUrl: `${baseUrl}/exa`, apiKey: "exa-key" },
        searxng: { baseUrl: `${baseUrl}/searxng` },
      },
    });

    await runWebSearch({ query: "nvda earnings", topic: "finance" }, toolContext(cfg));
    const tavilyBody = requests[0]?.body as Record<string, unknown>;
    expect(tavilyBody.max_results).toBe(4);
    expect(tavilyBody.search_depth).toBe("advanced");
    expect(tavilyBody.topic).toBe("finance");
    expect(tavilyBody.include_answer).toBe(true);
    expect(tavilyBody.include_raw_content).toBe(true);

    requests.length = 0;
    cfg.provider = "exa";
    await runWebSearch({ query: "papers", category: "research paper" }, toolContext(cfg));
    const exaBody = requests[0]?.body as Record<string, unknown>;
    expect(exaBody.numResults).toBe(8);
    expect(exaBody.category).toBe("research paper");

    requests.length = 0;
    cfg.provider = "searxng";
    await runWebSearch({ query: "typescript", category: "it", language: "en" }, toolContext(cfg));
    expect(requests[0]?.path).toContain("categories=it");
    expect(requests[0]?.path).toContain("language=en");
  });

  test("bundles clean monochrome SVG logos and per-provider option specs for all 19 providers", async () => {
    expect(webSearchProviderMeta("google-cse").options.maxResults?.max).toBe(10);
    expect(webSearchProviderMeta("linkup").options.maxResults).toBeUndefined();
    for (const meta of WEB_SEARCH_PROVIDERS) {
      expect(meta.options).toBeDefined();
      if (meta.id === "custom") continue;
      const svg = await Bun.file(
        join(process.cwd(), "ui/public/search-logos", `${meta.id}.svg`),
      ).text();
      expect(svg).toContain("<svg");
      expect(svg).toContain("viewBox=");
      expect(svg).not.toContain("<script");
      expect(svg).not.toContain("<foreignObject");
      expect(svg).not.toContain("<image");
    }
  });
});
