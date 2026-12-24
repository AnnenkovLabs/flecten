import type { McpDraft } from "../../../shared/mcp";
import { isHttpUrl } from "./adders";
import { commandDrafts } from "./command";
import { configDrafts, parseJson } from "./config-json";
import { tomlDrafts } from "./config-toml";
import type { Which } from "./draft";
import { linkDrafts } from "./links";
import { introduced } from "./popular";
import { type DraftContext, serverDraft } from "./source";

const MAX_INPUT = 200_000;

function urlDrafts(text: string, context: DraftContext): McpDraft[] | undefined {
  if (!isHttpUrl(text) || [" ", "\n", "\t"].some((blank) => text.includes(blank))) return undefined;
  if (!URL.canParse(text)) return undefined;
  const draft = serverDraft({ url: text }, context);
  return draft ? [draft] : [];
}

/** Recognizes whatever a person pastes. Unknown text gives no drafts. */
export async function detectMcp(
  text: string,
  options: { which?: Which } = {},
): Promise<McpDraft[]> {
  if (text.length > MAX_INPUT) return [];
  const source = text.trim();
  if (!source) return [];
  const context: DraftContext = { which: options.which ?? Bun.which, taken: new Set() };
  try {
    const json = () => {
      const value = parseJson(source);
      return value && configDrafts(value, context);
    };
    const drafts =
      linkDrafts(source, context) ??
      json() ??
      tomlDrafts(source, context) ??
      urlDrafts(source, context) ??
      commandDrafts(source, context) ??
      [];
    return drafts.map(introduced);
  } catch {
    // Broken escapes or absurd nesting in pasted text mean it is not recognized.
    return [];
  }
}
