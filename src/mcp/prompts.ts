import type { Client } from "@modelcontextprotocol/client";
import { z } from "zod";
import { McpResourceDataSchema, resourceContent } from "./resources";

const PromptTextSchema = z.object({
  type: z.literal("text"),
  text: z.string(),
});

const PromptImageSchema = z.object({
  type: z.literal("image"),
  data: z.string(),
  mimeType: z.string(),
});

const PromptAudioSchema = z.object({
  type: z.literal("audio"),
  data: z.string(),
  mimeType: z.string(),
});

const PromptResourceSchema = z
  .object({
    type: z.literal("resource"),
    resource: McpResourceDataSchema,
  })
  .transform((value) => ({
    type: "resource" as const,
    resource: resourceContent(value.resource),
  }));

const PromptResourceLinkSchema = z.object({
  type: z.literal("resource_link"),
  uri: z.string().min(1),
  name: z.string().min(1),
  description: z.string().optional(),
  mimeType: z.string().optional(),
});

export const McpPromptContentSchema = z.union([
  PromptTextSchema,
  PromptImageSchema,
  PromptAudioSchema,
  PromptResourceSchema,
  PromptResourceLinkSchema,
]);

export const McpPromptMessageSchema = z.object({
  role: z.enum(["user", "assistant"]),
  content: McpPromptContentSchema,
});

const McpPromptArgumentSchema = z.object({
  name: z.string().min(1),
  description: z.string().optional(),
  required: z.boolean().optional(),
});

export const McpPromptSchema = z.object({
  name: z.string().min(1),
  title: z.string().optional(),
  description: z.string().optional(),
  arguments: z.array(McpPromptArgumentSchema).optional(),
});

const ListPromptsResultSchema = z.object({ prompts: z.array(McpPromptSchema) });

const GetPromptResultSchema = z.object({
  description: z.string().optional(),
  messages: z.array(McpPromptMessageSchema),
});

const PromptArgumentsSchema = z.record(z.string().min(1), z.string());

export type McpPromptContent = z.infer<typeof McpPromptContentSchema>;
export type McpPromptMessage = z.infer<typeof McpPromptMessageSchema>;
export type McpPrompt = z.infer<typeof McpPromptSchema>;
export type McpPromptArgument = z.infer<typeof McpPromptArgumentSchema>;

export interface McpPromptResult {
  description?: string | undefined;
  messages: McpPromptMessage[];
}

function invalid(method: string, error: z.ZodError): Error {
  return new Error(`MCP ${method} returned invalid data: ${error.message}`);
}

/** The cached prompt list of one server. The SDK walks the pages. */
export class McpPromptCatalog {
  readonly #client: () => Client | undefined;
  readonly #timeoutMs: number;
  #prompts: McpPrompt[] | undefined;
  #generation = 0;

  constructor(client: () => Client | undefined, timeoutMs: number) {
    this.#client = client;
    this.#timeoutMs = timeoutMs;
  }

  async listAllPrompts(signal?: AbortSignal): Promise<McpPrompt[]> {
    if (this.#prompts !== undefined) return this.#prompts;
    const generation = this.#generation;
    const result = await this.#connected().listPrompts(undefined, this.#options(signal));
    const parsed = ListPromptsResultSchema.safeParse(result);
    if (!parsed.success) throw invalid("prompts/list", parsed.error);
    if (generation === this.#generation) this.#prompts = parsed.data.prompts;
    return parsed.data.prompts;
  }

  async getPrompt(
    name: string,
    args: Record<string, string> = {},
    signal?: AbortSignal,
  ): Promise<McpPromptResult> {
    if (name.trim().length === 0) throw new Error("MCP prompt name is required");
    const parsedArgs = PromptArgumentsSchema.safeParse(args);
    if (!parsedArgs.success) {
      throw new Error("MCP prompt arguments must be a record of strings");
    }
    const result = await this.#connected().getPrompt(
      {
        name,
        ...(Object.keys(parsedArgs.data).length > 0 ? { arguments: parsedArgs.data } : {}),
      },
      this.#options(signal),
    );
    const parsed = GetPromptResultSchema.safeParse(result);
    if (!parsed.success) throw invalid("prompts/get", parsed.error);
    return parsed.data;
  }

  invalidate(): void {
    this.#generation += 1;
    this.#prompts = undefined;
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
