import type { Client } from "@modelcontextprotocol/client";
import { z } from "zod";

const AnnotationsSchema = z.record(z.string(), z.unknown());

export const McpResourceSchema = z.object({
  uri: z.string().min(1),
  name: z.string(),
  title: z.string().optional(),
  description: z.string().optional(),
  mimeType: z.string().optional(),
  size: z.number().int().nonnegative().optional(),
  annotations: AnnotationsSchema.optional(),
});

export const McpResourceTemplateSchema = z.object({
  uriTemplate: z.string().min(1),
  name: z.string(),
  title: z.string().optional(),
  description: z.string().optional(),
  mimeType: z.string().optional(),
  annotations: AnnotationsSchema.optional(),
});

const ResourceTextSchema = z.object({
  uri: z.string().min(1),
  mimeType: z.string().optional(),
  text: z.string(),
});

const ResourceBlobSchema = z.object({
  uri: z.string().min(1),
  mimeType: z.string().optional(),
  blob: z.string(),
});

export const McpResourceDataSchema = z.union([ResourceTextSchema, ResourceBlobSchema]);

export type McpResourceData = z.infer<typeof McpResourceDataSchema>;

export type McpResourceContent =
  | { kind: "text"; uri: string; mimeType?: string; text: string }
  | { kind: "blob"; uri: string; mimeType?: string; blob: string };

export function resourceContent(data: McpResourceData): McpResourceContent {
  return "text" in data
    ? {
        kind: "text",
        uri: data.uri,
        ...(data.mimeType === undefined ? {} : { mimeType: data.mimeType }),
        text: data.text,
      }
    : {
        kind: "blob",
        uri: data.uri,
        ...(data.mimeType === undefined ? {} : { mimeType: data.mimeType }),
        blob: data.blob,
      };
}

const McpResourceContentSchema = McpResourceDataSchema.transform(resourceContent);

const ListResourcesResultSchema = z.object({ resources: z.array(McpResourceSchema) });

const ListResourceTemplatesResultSchema = z.object({
  resourceTemplates: z.array(McpResourceTemplateSchema),
});

const ReadResourceResultSchema = z.object({
  contents: z.array(McpResourceContentSchema).min(1),
});

export type McpResource = z.infer<typeof McpResourceSchema>;
export type McpResourceTemplate = z.infer<typeof McpResourceTemplateSchema>;

function invalid(method: string, error: z.ZodError): Error {
  return new Error(`MCP ${method} returned invalid data: ${error.message}`);
}

/** Cached lists of one server. The SDK walks the pages. */
export class McpResourceCatalog {
  readonly #client: () => Client | undefined;
  readonly #timeoutMs: number;
  #resources: McpResource[] | undefined;
  #templates: McpResourceTemplate[] | undefined;
  #generation = 0;

  constructor(client: () => Client | undefined, timeoutMs: number) {
    this.#client = client;
    this.#timeoutMs = timeoutMs;
  }

  async listAllResources(signal?: AbortSignal): Promise<McpResource[]> {
    if (this.#resources !== undefined) return this.#resources;
    const generation = this.#generation;
    const result = await this.#connected().listResources(undefined, this.#options(signal));
    const parsed = ListResourcesResultSchema.safeParse(result);
    if (!parsed.success) throw invalid("resources/list", parsed.error);
    if (generation === this.#generation) this.#resources = parsed.data.resources;
    return parsed.data.resources;
  }

  async listAllResourceTemplates(signal?: AbortSignal): Promise<McpResourceTemplate[]> {
    if (this.#templates !== undefined) return this.#templates;
    const generation = this.#generation;
    const result = await this.#connected().listResourceTemplates(undefined, this.#options(signal));
    const parsed = ListResourceTemplatesResultSchema.safeParse(result);
    if (!parsed.success) throw invalid("resources/templates/list", parsed.error);
    if (generation === this.#generation) this.#templates = parsed.data.resourceTemplates;
    return parsed.data.resourceTemplates;
  }

  async readResource(uri: string, signal?: AbortSignal): Promise<McpResourceContent[]> {
    if (uri.trim().length === 0) throw new Error("MCP resource uri is required");
    const result = await this.#connected().readResource({ uri }, this.#options(signal));
    const parsed = ReadResourceResultSchema.safeParse(result);
    if (!parsed.success) throw invalid("resources/read", parsed.error);
    return parsed.data.contents;
  }

  invalidate(): void {
    this.#generation += 1;
    this.#resources = undefined;
    this.#templates = undefined;
  }

  #connected(): Client {
    const client = this.#client();
    if (!client) throw new Error("MCP server is not connected");
    return client;
  }

  #options(signal: AbortSignal | undefined) {
    return {
      timeout: this.#timeoutMs,
      cacheMode: "refresh" as const,
      ...(signal === undefined ? {} : { signal }),
    };
  }
}
