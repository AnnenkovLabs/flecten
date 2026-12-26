import { describe, expect, test } from "bun:test";
import { join } from "node:path";
import { WEB_SEARCH_PROVIDERS, webSearchProviderMeta } from "../../shared/web-search";

describe("19 web & AI search providers", () => {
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
