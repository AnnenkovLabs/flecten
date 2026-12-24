import type { Page } from "playwright-core";
import { z } from "zod";

const ALPHABET = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
const TIMEOUT_MS = 5_000;

const MapSchema = z.object({
  sources: z.array(z.string().nullable()),
  sourceRoot: z.string().optional(),
  mappings: z.string(),
});

/** [generated column, source index, original line, original column], all 0-based. */
type Segment = [number, number, number, number];

export interface SourceMap {
  sources: string[];
  lines: Segment[][];
}

/** Base64 VLQ `mappings` of a source map, one list of segments per generated line. */
export function decodeMappings(mappings: string): Segment[][] {
  const lines: Segment[][] = [[]];
  const state = [0, 0, 0, 0];
  let fields: number[] = [];
  let value = 0;
  let shift = 0;
  const close = () => {
    if (fields.length >= 4) {
      for (let i = 0; i < 4; i += 1) state[i] = (state[i] ?? 0) + (fields[i] ?? 0);
      lines.at(-1)?.push([...state] as Segment);
    } else if (fields.length === 1) state[0] = (state[0] ?? 0) + (fields[0] ?? 0);
    fields = [];
  };
  for (const character of mappings) {
    if (character === "," || character === ";") {
      close();
      if (character === ";") {
        lines.push([]);
        state[0] = 0;
      }
      continue;
    }
    const digit = ALPHABET.indexOf(character);
    if (digit < 0) continue;
    value += (digit & 31) * 2 ** shift;
    if (digit & 32) {
      shift += 5;
      continue;
    }
    fields.push(value % 2 ? -Math.floor(value / 2) : value / 2);
    value = 0;
    shift = 0;
  }
  close();
  return lines;
}

/** Position in the original source; `line` and `column` are 0-based on both sides. */
export function originalPosition(map: SourceMap, line: number, column: number) {
  const segments = map.lines[line];
  const hit = segments?.findLast((segment) => segment[0] <= column) ?? segments?.[0];
  if (!hit) return undefined;
  const source = map.sources[hit[1]];
  return source === undefined ? undefined : { source, line: hit[2], column: hit[3] };
}

// ponytail: index maps with `sections` are not read; add them when a bundler in use emits them.
export function parseSourceMap(text: string): SourceMap | undefined {
  try {
    const map = MapSchema.parse(JSON.parse(text));
    const base = map.sourceRoot ?? "";
    const root = base && !base.endsWith("/") ? `${base}/` : base;
    return {
      sources: map.sources.map((source) => `${root}${source ?? "(unknown)"}`),
      lines: decodeMappings(map.mappings),
    };
  } catch {
    return undefined;
  }
}

/** The address after `sourceMappingURL=` in the last such comment of a script or stylesheet. */
function mapReference(code: string): string | undefined {
  const marker = "sourceMappingURL=";
  const at = code.lastIndexOf(marker);
  if (at < 0) return undefined;
  const rest = code.slice(at + marker.length).split("\n")[0] ?? "";
  return (rest.split("*/")[0] ?? "").trim() || undefined;
}

/** Source maps of one page, fetched once per report with the page's own cookies. */
export class SourceMaps {
  private readonly cache = new Map<string, Promise<SourceMap | undefined>>();

  constructor(private readonly page: Page) {}

  private async text(url: string): Promise<string | undefined> {
    if (url.startsWith("data:")) {
      const comma = url.indexOf(",");
      const data = url.slice(comma + 1);
      return url.slice(0, comma).endsWith(";base64")
        ? Buffer.from(data, "base64").toString("utf8")
        : decodeURIComponent(data);
    }
    try {
      const response = await this.page.context().request.get(url, { timeout: TIMEOUT_MS });
      return response.ok() ? await response.text() : undefined;
    } catch {
      return undefined;
    }
  }

  /** The map at `reference`, written relative to `base`. */
  map(reference: string, base: string): Promise<SourceMap | undefined> {
    let url: string;
    try {
      url = reference.startsWith("data:") ? reference : new URL(reference, base).href;
    } catch {
      return Promise.resolve(undefined);
    }
    const cached = this.cache.get(url);
    if (cached) return cached;
    const loaded = this.text(url).then((text) => (text ? parseSourceMap(text) : undefined));
    this.cache.set(url, loaded);
    return loaded;
  }

  private forScript(url: string): Promise<SourceMap | undefined> {
    const key = `script ${url}`;
    let loaded = this.cache.get(key);
    if (!loaded) {
      loaded = this.text(url).then((code) => {
        const reference = code ? mapReference(code) : undefined;
        return reference ? this.map(reference, url) : undefined;
      });
      this.cache.set(key, loaded);
    }
    return loaded;
  }

  /** `source:line:column` behind a 1-based position in a served script. */
  async locate(url: string, line: number, column: number): Promise<string | undefined> {
    if (!url.startsWith("http")) return undefined;
    const map = await this.forScript(url);
    const hit = map && originalPosition(map, line - 1, column - 1);
    return hit ? `${hit.source}:${hit.line + 1}:${hit.column + 1}` : undefined;
  }

  /** A stack trace with the original position written after every frame that has one. */
  async mapStack(stack: string): Promise<string> {
    const lines = await Promise.all(
      stack.split("\n").map(async (text) => {
        const start = text.indexOf("http");
        if (start < 0) return text;
        const end = text.indexOf(")", start);
        const parts = text.slice(start, end < 0 ? undefined : end).split(":");
        const column = Number(parts.pop());
        const line = Number(parts.pop());
        if (!Number.isInteger(line) || !Number.isInteger(column)) return text;
        const original = await this.locate(parts.join(":"), line, column);
        return original ? `${text}  -> ${original}` : text;
      }),
    );
    return lines.join("\n");
  }
}
