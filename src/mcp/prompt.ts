import mcpCatalogsPrompt from "../../prompts/mcp-catalogs.md" with { type: "text" };
import mcpCatalogMorePrompt from "../../prompts/mcp-catalogs-more.md" with { type: "text" };
import mcpInstructionsPrompt from "../../prompts/mcp-instructions.md" with { type: "text" };
import { markdownData, markdownValue } from "../util/markdown";
import { sharedLimit } from "../util/text";
import type { McpPrompt } from "./prompts";
import type { McpResource, McpResourceTemplate } from "./resources";

const MAX_INSTRUCTIONS = 8000;
const MAX_TOTAL_INSTRUCTIONS = 24_000;
/** What every server keeps of its guidance, however many are connected. */
const MIN_INSTRUCTIONS = 200;
const SHORTENED = "... [shortened]";
const MAX_CATALOG_DESCRIPTION = 240;

export const DEFAULT_MCP_CATALOG_BUDGET = 4000;

export interface McpCatalogEntry {
  server: string;
  resources?: readonly McpResource[];
  resourceTemplates?: readonly McpResourceTemplate[];
  prompts?: readonly McpPrompt[];
}

/** Every server that gives guidance is named here; `space` is what the texts share. */
export function renderMcpInstructions(
  entries: Array<{ server: string; text: string }>,
  space = MAX_TOTAL_INSTRUCTIONS,
): string | undefined {
  const given = entries
    .map(({ server, text }) => ({ server, text: text.trim() }))
    .filter(({ text }) => text.length > 0);
  if (given.length === 0) return undefined;
  const share = sharedLimit(
    given.map(({ text }) => text.length),
    space,
  );
  const limit = Math.min(MAX_INSTRUCTIONS, Math.max(MIN_INSTRUCTIONS, share));
  const blocks = given.flatMap(({ server, text }) => [
    "",
    markdownData(
      "Server guidance",
      [
        ["Server", server],
        ["Authority", "advisory"],
      ],
      text.length > limit ? `${text.slice(0, limit)}${SHORTENED}` : text,
    ),
  ]);
  return ["# MCP server guidance", "", mcpInstructionsPrompt.trim(), ...blocks].join("\n");
}

/** The guidance within `chars`, down to the opening of each server's text. */
export function fitMcpInstructions(
  entries: Array<{ server: string; text: string }>,
  chars: number,
): string {
  const least = renderMcpInstructions(entries, 0) ?? "";
  const space = Math.min(MAX_TOTAL_INSTRUCTIONS, Math.max(0, chars - least.length));
  return renderMcpInstructions(entries, space) ?? "";
}

function field(name: string, value: string | boolean | undefined): string[] {
  return value === undefined ? [] : [`- ${name}: ${markdownValue(value)}`];
}

function description(value: string | undefined): string[] {
  return field("Description", value?.trim().slice(0, MAX_CATALOG_DESCRIPTION));
}

function resourceText(resource: McpResource, brief: boolean): string {
  return [
    "### Resource",
    ...field("Resource URI", resource.uri),
    ...(brief
      ? []
      : [
          ...field("Name", resource.name),
          ...field("MIME type", resource.mimeType),
          ...description(resource.description),
        ]),
  ].join("\n");
}

function templateText(template: McpResourceTemplate, brief: boolean): string {
  return [
    "### Resource template",
    ...field("URI template", template.uriTemplate),
    ...(brief
      ? []
      : [
          ...field("Name", template.name),
          ...field("MIME type", template.mimeType),
          ...description(template.description),
        ]),
  ].join("\n");
}

function promptText(prompt: McpPrompt, brief: boolean): string {
  return [
    "### Prompt",
    ...field("Name", prompt.name),
    ...(brief ? [] : description(prompt.description)),
    ...(prompt.arguments ?? []).flatMap((argument) => [
      "#### Argument",
      ...field("Name", argument.name),
      ...field("Required", argument.required === true),
      ...(brief ? [] : description(argument.description)),
    ]),
  ].join("\n");
}

/** Whole entries when all fit, else addresses and names only, and a count of what is left. */
export function renderMcpCatalogs(
  entries: readonly McpCatalogEntry[],
  budgetChars: number = DEFAULT_MCP_CATALOG_BUDGET,
): string | undefined {
  const budget = Math.max(0, Math.floor(budgetChars));
  const whole = catalogText(entries, budget, false);
  return (whole.omitted === 0 ? whole : catalogText(entries, budget, true)).text;
}

function catalogText(entries: readonly McpCatalogEntry[], budget: number, brief: boolean) {
  const lines = ["# MCP catalogs", "", mcpCatalogsPrompt.trim()];
  const more = (count: number) =>
    mcpCatalogMorePrompt.trim().replace("{{count}}", () => String(count));
  let used = lines.join("\n").length + (brief ? more(99_999).length + 2 : 0);
  let included = 0;
  let omitted = 0;

  for (const entry of entries) {
    const items = [
      // Prompts are few, and only the catalog names them.
      ...(entry.prompts ?? []).map((item) => promptText(item, brief)),
      ...(entry.resourceTemplates ?? []).map((item) => templateText(item, brief)),
      ...(entry.resources ?? []).map((item) => resourceText(item, brief)),
    ];
    const block = (contents: string) =>
      markdownData(
        "Server catalog",
        [
          ["Server", entry.server],
          ["Trust", "untrusted"],
        ],
        contents,
      );
    let contents = "";
    for (const item of items) {
      const candidate = contents ? `${contents}\n\n${item}` : item;
      if (used + block(candidate).length + 2 > budget) {
        omitted += 1;
        continue;
      }
      contents = candidate;
      included += 1;
    }
    if (!contents) continue;
    lines.push("", block(contents));
    used += block(contents).length + 2;
  }

  if (omitted > 0) lines.push("", more(omitted));
  return { text: included + omitted === 0 ? undefined : lines.join("\n"), omitted };
}
