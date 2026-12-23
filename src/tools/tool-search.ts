import { z } from "zod";
import description from "../../prompts/tool-description-tool-search.md" with { type: "text" };
import type { Message } from "../core/types";
import { isObject } from "../util/json";
import { sharedLimit } from "../util/text";
import { STOPWORDS } from "./grep/ranking";
import { defineTool, type Tool, type ToolLoading } from "./types";
import { tokenizeIdentifierTerms } from "./util/code-symbols";

export const TOOL_SEARCH = "tool_search";
/** Tools whose description lists what is connected right now. */
export const LIVE_TEXT_TOOLS: ReadonlySet<string> = new Set([TOOL_SEARCH, "chats"]);
/**
 * Schemas loaded at once. Some APIs refuse a request with more than 128 tools, and the tools that
 * never wait need their share, so a further load puts the oldest one back to waiting.
 */
export const MAX_LOADED_TOOLS = 80;
const MAX_NAMES = 128;
/** Room for the names of all waiting tools; past it the largest groups are only counted. */
const LISTING_CHARS = 32_000;
const DEFAULT_LIMIT = 5;
/** A query naming a group this small loads all of it. */
const WHOLE_GROUP = 8;
/** Chats saved before `tool_search` loaded tools through this name. */
const LEGACY_CATALOG = "tool_catalog";

const NamesSchema = z.array(z.string().min(1).max(256)).max(MAX_NAMES);
const LegacyActivationSchema = z.object({ operation: z.literal("activate"), names: NamesSchema });
/** `data` of a result that loaded tools; history keeps the names, so they stay loaded. */
export const ToolLoadSchema = z.object({
  kind: z.literal(TOOL_SEARCH),
  loaded: NamesSchema,
  /** What the model must read even where the protocol expands the loaded tools itself. */
  note: z.string().optional(),
});

const LEVELS: readonly ToolLoading[] = ["rare", "common", "large"];

/** Waiting tools are not sent to the model until it loads them. */
export function waitsFor(tool: Tool, upTo: ToolLoading): boolean {
  if (tool.source === "mcp") return true;
  return tool.loading !== undefined && LEVELS.indexOf(tool.loading) <= LEVELS.indexOf(upTo);
}

/** Successful typed calls are durable state. Text from model summaries cannot load tools. */
export function restoredToolLoads(messages: readonly Message[]): string[] {
  let names = new Set<string>();
  const legacy = new Map<string, string[]>();
  for (const message of messages) {
    if (message.role === "user" && message.contextSummary) {
      // The stored field keeps its first name, so older checkpoints restore.
      const parsed = NamesSchema.safeParse(message.contextSummary.activeMcpTools);
      names = new Set(parsed.success ? parsed.data : []);
      legacy.clear();
    } else if (message.role === "assistant") {
      for (const call of message.toolCalls) {
        if (call.name !== LEGACY_CATALOG) continue;
        const parsed = LegacyActivationSchema.safeParse(call.args);
        if (parsed.success) legacy.set(call.id, parsed.data.names);
      }
    } else if (message.role === "tool") {
      for (const name of message.loadedTools ?? []) names.add(name);
      if (message.name !== LEGACY_CATALOG) continue;
      const activated = legacy.get(message.toolCallId);
      legacy.delete(message.toolCallId);
      if (!message.isError) for (const name of activated ?? []) names.add(name);
    }
  }
  return [...names];
}

function typeOf(schema: Record<string, unknown>): string {
  if (Array.isArray(schema.enum)) return schema.enum.map((value) => String(value)).join(" | ");
  if (schema.const !== undefined) return String(schema.const);
  const branches = schema.anyOf ?? schema.oneOf;
  if (Array.isArray(branches)) return branches.filter(isObject).map(typeOf).join(" or ");
  if (schema.type === "array" && isObject(schema.items)) return `array of ${typeOf(schema.items)}`;
  return Array.isArray(schema.type) ? schema.type.join(" or ") : String(schema.type ?? "value");
}

function parameterLines(schema: Record<string, unknown>, indent = ""): string[] {
  if (!isObject(schema.properties)) return [];
  const required = Array.isArray(schema.required) ? schema.required : [];
  return Object.entries(schema.properties).flatMap(([name, value]) => {
    const field = isObject(value) ? value : {};
    const need = required.includes(name) ? "required" : "optional";
    const text = typeof field.description === "string" ? `: ${field.description}` : "";
    const inner = field.type === "array" && isObject(field.items) ? field.items : field;
    return [
      `${indent}- ${name} (${typeOf(field)}, ${need})${text}`,
      ...parameterLines(inner, `${indent}  `),
    ];
  });
}

/** Name, full description and parameters, as the model reads them after a load. */
export function describeTool(tool: Tool): string {
  const lines = parameterLines(tool.parameters);
  return [
    `## ${tool.name}`,
    tool.description,
    lines.length ? `Parameters:\n${lines.join("\n")}` : "Parameters: none.",
  ].join("\n\n");
}

function queryTerms(query: string): string[] {
  const terms = tokenizeIdentifierTerms(query);
  const words = terms.length ? terms : query.toLowerCase().split(" ");
  return [...new Set(words.filter((word) => word.length > 0 && !STOPWORDS.has(word)))];
}

function score(tool: Tool, terms: readonly string[]): number {
  const name = tool.name.toLowerCase();
  const nameWords = tokenizeIdentifierTerms(tool.name);
  const group = tool.group?.toLowerCase() ?? "";
  const text = tool.description.toLowerCase();
  const lines = parameterLines(tool.parameters);
  const argNames = lines.map((line) => line.slice(0, line.indexOf("("))).join(" ");
  const args = lines.join(" ").toLowerCase();
  let total = 0;
  for (const term of terms) {
    if (name === term) total += 100;
    else if (nameWords.includes(term)) total += 10;
    // A plural or a longer form of a name word, such as "panes" for "pane".
    else if (name.includes(term) || nameWords.some((w) => w.length > 2 && term.startsWith(w)))
      total += 6;
    if (group.includes(term)) total += 4;
    if (text.includes(term)) total += 3;
    if (argNames.toLowerCase().includes(term)) total += 2;
    else if (args.includes(term)) total += 1;
  }
  return total;
}

export function rankTools(tools: readonly Tool[], query: string, limit: number): Tool[] {
  const terms = queryTerms(query);
  return tools
    .map((tool) => ({ tool, score: score(tool, terms) }))
    .filter((entry) => entry.score > 0)
    .sort((a, b) => b.score - a.score || a.tool.name.localeCompare(b.tool.name))
    .slice(0, limit)
    .map((entry) => entry.tool);
}

/** The small groups a query names, whole: they are usually used together. */
function namedGroups(tools: readonly Tool[], query: string): Tool[] {
  const words = new Set([...queryTerms(query), ...query.toLowerCase().split(" ")]);
  const named = tools.filter(
    (tool) => tool.group && (words.has(tool.group) || words.has(`${tool.group}s`)),
  );
  return named.filter(
    (tool) => named.filter((other) => other.group === tool.group).length <= WHOLE_GROUP,
  );
}

/**
 * Every waiting tool by name under its group or MCP server, and nothing else about it. When that
 * takes too much room, the longest groups name as many tools as fit and say how many remain.
 */
export function listing(tools: readonly Tool[], space = LISTING_CHARS): string {
  const groups = new Map<string, string[]>();
  for (const tool of tools) {
    const group = tool.group ?? "other";
    groups.set(group, [...(groups.get(group) ?? []), tool.name]);
  }
  const lines = [...groups]
    .sort(([a], [b]) => a.localeCompare(b))
    .map(([group, names]) => ({ group, names: names.sort() }));
  const limit = sharedLimit(
    lines.map(({ names }) => names.join(", ").length),
    space,
  );
  return lines
    .map(({ group, names }) => {
      let used = 0;
      const shown = names.filter((name) => {
        used += name.length + 2;
        return used <= limit + 2;
      });
      const rest = names.length - shown.length;
      const more = rest ? `${shown.length ? ", and " : ""}${rest} more, found by \`query\`` : "";
      return `- ${group}: ${shown.join(", ")}${more}`;
    })
    .join("\n");
}

const InputSchema = z
  .object({
    names: z
      .array(z.string().min(1).max(256))
      .min(1)
      .max(MAX_LOADED_TOOLS)
      .optional()
      .describe("Exact names from the list."),
    query: z.string().trim().min(1).max(256).optional().describe("What you need."),
    limit: z
      .number()
      .int()
      .min(1)
      .max(50)
      .optional()
      .describe("Query matches to load, 5 by default."),
  })
  .strict();

/** Adds to the loaded tools; past the limit the ones loaded first wait again. */
export function loadTools(loaded: Set<string>, names: Iterable<string>): void {
  for (const name of names) loaded.add(name);
  for (const oldest of loaded) {
    if (loaded.size <= MAX_LOADED_TOOLS) break;
    loaded.delete(oldest);
  }
}

/** The registry owns what is loaded; permissions and validation of loaded tools stay unchanged. */
export function toolSearchTool(
  waiting: readonly Tool[],
  ready: ReadonlySet<string>,
  loaded: Set<string>,
): Tool {
  return defineTool({
    name: TOOL_SEARCH,
    description: `${description.trim()}\n\n${listing(waiting)}`,
    schema: InputSchema.refine((input) => input.names || input.query, {
      message: "Pass names, query, or both.",
    }),
    parametersSchema: InputSchema,
    permission: () => null,
    async execute(input) {
      const found = new Set<Tool>();
      const callable = new Set<string>();
      const notes: string[] = [];
      for (const name of input.names ?? []) {
        const tool = waiting.find((entry) => entry.name === name);
        if (tool) found.add(tool);
        else if (ready.has(name)) callable.add(name);
        else {
          const closest = rankTools(waiting, name, 3).map((entry) => entry.name);
          notes.push(
            `Unknown tool: ${name}.${closest.length ? ` Closest: ${closest.join(", ")}.` : ""}`,
          );
        }
      }
      if (input.query) {
        const matches = [
          ...namedGroups(waiting, input.query),
          ...rankTools(waiting, input.query, input.limit ?? DEFAULT_LIMIT),
        ];
        for (const tool of matches) found.add(tool);
        if (!matches.length) notes.push(`No waiting tool matched "${input.query}".`);
      }
      // Loading again would only move the tool in the request and cost the cached prefix.
      for (const tool of found) {
        if (!loaded.has(tool.name)) continue;
        found.delete(tool);
        callable.add(tool.name);
      }
      for (const name of callable) notes.push(`${name} is already available. Call it directly.`);
      const chosen = [...found].slice(0, MAX_LOADED_TOOLS);
      if (found.size > chosen.length)
        notes.push(
          `${found.size - chosen.length} more tools matched and were not loaded. Ask for them by name or with a narrower query.`,
        );
      const names = chosen.map((tool) => tool.name);
      loadTools(loaded, names);
      const note = notes.join("\n");
      return {
        ok: names.length > 0 || callable.size > 0,
        output: [note, ...chosen.map(describeTool)].filter(Boolean).join("\n\n"),
        ...(names.length || callable.size ? {} : { error: "No tool was loaded." }),
        data: { kind: TOOL_SEARCH, loaded: names, ...(note ? { note } : {}) },
      };
    },
  });
}

/** The answer to a call of a tool that is still waiting: it is loaded by this very answer. */
export function notLoadedResult(tool: Tool) {
  const error = `${tool.name} was not loaded yet. It is loaded now: call it again with its parameters.`;
  return {
    ok: false,
    output: describeTool(tool),
    error,
    data: { kind: TOOL_SEARCH, loaded: [tool.name], note: error, errorKind: "tool_not_loaded" },
  };
}
