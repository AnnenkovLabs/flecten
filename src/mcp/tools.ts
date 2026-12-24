import { AjvJsonSchemaValidator } from "@modelcontextprotocol/client/validators/ajv";
import { z } from "zod";
import type { McpResultData } from "../../shared/mcp";
import type { ToolResult } from "../core/types";
import type { Tool } from "../tools/types";
import { isObject } from "../util/json";
import { redact } from "../util/redact";
import { mcpAppMeta } from "./app-meta";
import type { McpServerConfig } from "./config";
import { ELICITATION_WAIT_MS } from "./elicitation";
import { mcpMedia } from "./media";

const MAX_DESCRIPTION = 2000;
/** Schemas load one by one on demand, so only a broken one is this large. */
const MAX_SCHEMA_CHARS = 100_000;
const MAX_OUTPUT_CHARS = 2_000_000;
/** A larger result is not kept for the widget: it would weigh down every saved chat. */
const MAX_APP_RESULT_CHARS = 1_000_000;

export interface McpToolDefinition {
  name: string;
  title?: string | undefined;
  description?: string | undefined;
  inputSchema: Record<string, unknown>;
  annotations?:
    | {
        title?: string | undefined;
        readOnlyHint?: boolean | undefined;
        destructiveHint?: boolean | undefined;
        openWorldHint?: boolean | undefined;
      }
    | undefined;
  icons?: Array<{ src: string; theme?: string | undefined }> | undefined;
  _meta?: Record<string, unknown> | undefined;
}

export interface McpCallToolResult {
  content?: unknown;
  structuredContent?: unknown;
  isError?: boolean | undefined;
  _meta?: unknown;
}

export interface McpToolCallOptions {
  signal: AbortSignal;
  timeoutMs: number;
  maxTotalTimeoutMs?: number;
  onProgress?: () => void;
  meta?: Record<string, unknown>;
}

export interface McpToolCaller {
  callTool(
    name: string,
    args: Record<string, unknown>,
    options: McpToolCallOptions,
  ): Promise<McpCallToolResult>;
}

export const MAX_TOOL_PAGES = 100;

export function mcpToolTitle(tool: McpToolDefinition): string {
  return tool.title ?? tool.annotations?.title ?? tool.name;
}

function shortHash(value: string): string {
  let hash = 2166136261;
  for (let index = 0; index < value.length; index += 1) {
    hash ^= value.charCodeAt(index);
    hash = Math.imul(hash, 16777619);
  }
  return (hash >>> 0).toString(36).padStart(7, "0").slice(0, 7);
}

export function mcpToolName(serverId: string, name: string): string {
  const raw = `mcp_${serverId}_${name}`.replace(/[^A-Za-z0-9_-]/g, "_");
  if (raw.length <= 64) return raw;
  return hashedName(raw, raw);
}

/** A name of its own for a tool whose usual name another one took, such as `a.b` next to `a_b`. */
export function distinctToolName(taken: string, serverId: string, name: string): string {
  return hashedName(taken, `${serverId}/${name}`);
}

function hashedName(name: string, identity: string): string {
  return `${name.slice(0, 56)}_${shortHash(identity)}`;
}

function byteLength(base64: string): number {
  const clean = base64.replace(/\s+/g, "");
  return Math.max(0, Math.floor((clean.length * 3) / 4));
}

export function mcpBlockText(block: unknown): string {
  if (!isObject(block)) return String(block);
  switch (block.type) {
    case "text":
      return typeof block.text === "string" ? block.text : "";
    case "image":
      return `[image ${typeof block.mimeType === "string" ? block.mimeType : "unknown"}, ${byteLength(typeof block.data === "string" ? block.data : "")} bytes]`;
    case "audio":
      return `[audio ${typeof block.mimeType === "string" ? block.mimeType : "unknown"}, ${byteLength(typeof block.data === "string" ? block.data : "")} bytes]`;
    case "resource_link":
      return `[resource ${typeof block.name === "string" ? block.name : ""}: ${typeof block.uri === "string" ? block.uri : ""}]`;
    case "resource": {
      const resource = isObject(block.resource) ? block.resource : {};
      const uri = typeof resource.uri === "string" ? resource.uri : "";
      if (typeof resource.text === "string") return resource.text;
      if (typeof resource.blob === "string") {
        return `[resource ${uri}, ${byteLength(resource.blob)} bytes]`;
      }
      return `[resource ${uri}]`;
    }
    default:
      return JSON.stringify(block);
  }
}

export interface McpResultInfo {
  serverName?: string | undefined;
  title?: string | undefined;
  /** `ui://` address of the tool's widget. */
  app?: string | undefined;
}

/** The structured value is already in the model's text when one block spells it out. */
function repeatsText(content: unknown[], structured: unknown): boolean {
  return content.some((block) => {
    if (!isObject(block) || block.type !== "text" || typeof block.text !== "string") return false;
    try {
      return Bun.deepEquals(JSON.parse(block.text), structured);
    } catch {
      return false;
    }
  });
}

function resultData(
  result: McpCallToolResult,
  server: string,
  tool: string,
  info: McpResultInfo,
): McpResultData {
  const app =
    info.app === undefined
      ? undefined
      : {
          uri: info.app,
          ...(JSON.stringify(result).length > MAX_APP_RESULT_CHARS
            ? {}
            : { result: result as Record<string, unknown> }),
        };
  return {
    kind: "mcp",
    server,
    ...(info.serverName === undefined ? {} : { serverName: info.serverName }),
    tool,
    ...(info.title === undefined ? {} : { title: info.title }),
    // A widget reads it from `app.result`.
    ...(app || result.structuredContent === undefined
      ? {}
      : { structuredContent: result.structuredContent }),
    ...(app ? { app } : {}),
  };
}

export function mcpResult(
  result: McpCallToolResult,
  serverId: string,
  toolName: string,
  info: McpResultInfo = {},
): ToolResult {
  const content = Array.isArray(result.content) ? result.content : [];
  let output = "";
  let truncated = false;
  const append = (part: string): void => {
    if (part.length === 0 || truncated) return;
    const separator = output.length > 0 ? "\n\n" : "";
    const remaining = MAX_OUTPUT_CHARS - output.length - separator.length;
    if (remaining <= 0) {
      truncated = true;
      return;
    }
    output += separator + part.slice(0, remaining);
    if (part.length > remaining) truncated = true;
  };
  for (const block of content) append(mcpBlockText(block));
  const message = output;
  const hasText = content.some(
    (block) => isObject(block) && block.type === "text" && Boolean(block.text),
  );
  const structured = result.structuredContent;
  if (
    structured !== undefined &&
    (!hasText || (info.app === undefined && !repeatsText(content, structured)))
  ) {
    append(`Structured result:\n${JSON.stringify(structured, null, 2)}`);
  }
  if (truncated) output += "\n\n[MCP output truncated at 2MB]";
  const data = resultData(result, serverId, toolName, info);

  if (result.isError) {
    const error = redact(message || `MCP tool ${serverId}/${toolName} failed without a message`);
    return { ok: false, output, error: error.slice(0, 8000), data };
  }
  return { ok: true, output: output || "(no output)", data };
}

function toolDescription(serverId: string, tool: McpToolDefinition): string {
  const given = tool.title ?? tool.annotations?.title;
  const title = given ? `${given}. ` : "";
  const text = `${title}MCP server "${serverId}". ${tool.description ?? ""}`.trim();
  return text.length > MAX_DESCRIPTION ? `${text.slice(0, MAX_DESCRIPTION - 3)}...` : text;
}

function parametersOf(tool: McpToolDefinition): Record<string, unknown> | undefined {
  const schema = tool.inputSchema;
  if (!isObject(schema) || schema.type !== "object") return undefined;
  if (JSON.stringify(schema).length > MAX_SCHEMA_CHARS) return undefined;
  const clone = structuredClone(schema);
  delete clone.$schema;
  delete clone.$id;
  return clone;
}

export interface McpToolAccess {
  readOnly?: boolean;
  serverName?: string | undefined;
}

const inputValidator = new AjvJsonSchemaValidator();

/** Why the arguments do not fit the tool's schema, or nothing. */
export function invalidInput(tool: McpToolDefinition, args: unknown): string | undefined {
  if (!isObject(args)) return `MCP tool ${tool.name} arguments must be a JSON object`;
  try {
    const validator = inputValidator.getValidator(tool.inputSchema);
    const result = validator(args);
    return result.valid ? undefined : result.errorMessage;
  } catch (error) {
    const detail = error instanceof Error ? error.message : String(error);
    return `MCP tool ${tool.name} inputSchema could not validate arguments: ${detail}`;
  }
}

export function createMcpTool(
  serverId: string,
  config: McpServerConfig,
  caller: McpToolCaller,
  tool: McpToolDefinition,
  name: string,
  access: McpToolAccess = {},
): Tool | undefined {
  const parameters = parametersOf(tool);
  if (!parameters) return undefined;
  const readOnly = access.readOnly === true;
  // Allow progress-resetting tools to run past a single inactivity window up to a bounded ceiling.
  const maxTotalTimeoutMs = Math.max(config.timeoutMs, Math.min(config.timeoutMs * 5, 600_000));

  return {
    name,
    description: toolDescription(serverId, tool),
    parameters,
    schema: z.record(z.string(), z.unknown()),
    source: "mcp",
    group: serverId,
    mutating: true,
    ...(tool.annotations?.readOnlyHint ? { readOnlyHint: true } : {}),
    // The caller ends a silent call after `timeoutMs`; this budget also covers a person answering.
    timeoutMs: () => maxTotalTimeoutMs + ELICITATION_WAIT_MS,
    provenance: () => ({ source: "mcp", ref: `${serverId}/${tool.name}` }),
    async execute(args, context): Promise<ToolResult> {
      if (readOnly) {
        return {
          ok: false,
          output: "",
          error: `MCP server ${serverId} is read-only; tool ${tool.name} was blocked before execution`,
        };
      }
      if (context.signal.aborted) {
        return { ok: false, output: "", error: "MCP tool aborted" };
      }
      const invalid = invalidInput(tool, args);
      if (invalid !== undefined) {
        return { ok: false, output: "", error: redact(invalid).slice(0, 8000) };
      }
      try {
        const result = await caller.callTool(tool.name, args as Record<string, unknown>, {
          signal: context.signal,
          timeoutMs: config.timeoutMs,
          maxTotalTimeoutMs,
          ...(context.reportProgress ? { onProgress: context.reportProgress } : {}),
          ...(context.invocationOrigin
            ? { meta: { "flecten.dev/invocation-origin": context.invocationOrigin } }
            : {}),
        });
        const output = mcpResult(result, serverId, tool.name, {
          serverName: access.serverName,
          title: mcpToolTitle(tool),
          app: mcpAppMeta(tool._meta).uri,
        });
        const media = mcpMedia(result.content);
        if (media.length > 0) {
          if (!context.saveMedia) throw new Error("MCP media requires session attachment storage");
          output.attachments = await context.saveMedia(media);
        }
        return output;
      } catch (error) {
        const detail = error instanceof Error ? error.message : String(error);
        return {
          ok: false,
          output: "",
          error: redact(`MCP tool ${serverId}/${tool.name} failed: ${detail}`).slice(0, 8000),
        };
      }
    },
  };
}
