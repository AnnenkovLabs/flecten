import { estimateTokens } from "./tokenizer";
import { PROFILE_4, type TokenProfile } from "./types";

export const DEFAULT_PROMPT_BUDGET_TOKENS = 32_000;
const MIN_TRIMMED_PART_CHARS = 160;
const TRIMMED_MARKER_RESERVE = 96;

export interface PromptTextPart {
  readonly text: string;
  /** Only first-party text whose source language is known may bypass translation. */
  readonly workingLanguage?: "en";
  /** Dynamic per-session/per-turn sections kept after the cached static prompt prefix. */
  readonly dynamic?: boolean;
  /** Static snapshot parts cached in staticText but ignored by PromptStability refresh checks. */
  readonly sessionFrozen?: boolean;
}

/** Splits assembled prompt blocks into cache-stable static prefix and dynamic tail. */
export function splitSystemParts(
  system: string,
  parts?: readonly PromptTextPart[],
): { staticText: string; dynamicText: string } {
  if (!parts || parts.length === 0) return { staticText: system, dynamicText: "" };
  const staticParts: string[] = [];
  const dynamicParts: string[] = [];
  for (const part of parts) {
    const text = part.text.trim();
    if (text.length === 0) continue;
    if (part.dynamic) dynamicParts.push(text);
    else staticParts.push(text);
  }
  if (staticParts.length === 0 || dynamicParts.length === 0) {
    return { staticText: system, dynamicText: "" };
  }
  return {
    staticText: staticParts.join("\n\n"),
    dynamicText: dynamicParts.join("\n\n"),
  };
}

export interface PromptBudgetPart extends PromptTextPart {
  readonly id: string;
  readonly required?: boolean;
  readonly external?: boolean;
  /** Shrinks the text to the given characters, and never below what must stay visible. */
  readonly fit?: (chars: number) => string;
}

export interface PromptBudgetSectionResult {
  readonly id: string;
  readonly tokens: number;
  readonly chars: number;
  readonly required: boolean;
  readonly external: boolean;
  readonly trimmed: boolean;
  readonly omitted: boolean;
}

export interface PromptBudgetResult {
  readonly text: string;
  readonly blocks: readonly PromptTextPart[];
  readonly parts: readonly PromptBudgetSectionResult[];
  readonly tokens: number;
  readonly visibleTokens: number;
  readonly externalTokens: number;
  readonly trimmed: readonly string[];
  readonly omitted: readonly string[];
  readonly overBudget: boolean;
}

export interface PromptBudgetInput {
  readonly parts: readonly PromptBudgetPart[];
  readonly maxTokens?: number;
  readonly profile?: TokenProfile;
}

function omissionMarker(removed: number): string {
  return `\n\n[... ${removed} chars omitted to fit the prompt budget ...]`;
}

function validCap(value: number | undefined): number {
  if (value !== undefined && Number.isFinite(value) && value > 0) return Math.floor(value);
  return DEFAULT_PROMPT_BUDGET_TOKENS;
}

/**
 * Fits the parts into the token cap: required parts stay whole, optional ones are trimmed or
 * omitted in order. Room is shared out in characters, then the text is measured with the token
 * estimator; when code, newlines or non-Latin text make the optional parts denser than the
 * profile, their room shrinks and they are fitted again, so `tokens` stays within the cap
 * whenever an optional part is left to cut.
 */
export function promptBudget(input: PromptBudgetInput): PromptBudgetResult {
  const profile = input.profile ?? PROFILE_4;
  const capTokens = validCap(input.maxTokens);
  let scale = 1;
  let result = fit(input.parts, capTokens, scale, profile);
  const fixed = result.parts
    .filter((part) => part.required)
    .reduce((total, part) => total + part.tokens, 0);
  for (
    let attempt = 0;
    attempt < 4 && result.tokens > capTokens && cuttable(result);
    attempt += 1
  ) {
    const flexible = result.tokens - fixed;
    const room = capTokens - fixed;
    scale *= room > 0 && flexible > 0 ? (room / flexible) * 0.98 : 0;
    result = fit(input.parts, capTokens, scale, profile);
  }
  return result;
}

/** An optional part is still in the text, so a smaller room can cut more. */
function cuttable(result: PromptBudgetResult): boolean {
  return result.parts.some((part) => !part.required && !part.omitted && part.chars > 0);
}

/** One pass: `scale` shrinks the character room of the optional parts. */
function fit(
  parts: readonly PromptBudgetPart[],
  capTokens: number,
  scale: number,
  profile: TokenProfile,
): PromptBudgetResult {
  const capChars = capTokens * profile.charsPerToken;
  const required = parts.filter((part) => part.required === true);
  const optional = parts.filter((part) => part.required !== true);
  const staticVisible: PromptTextPart[] = [];
  const dynamicVisible: PromptTextPart[] = [];
  const sections: PromptBudgetSectionResult[] = [];
  const trimmed: string[] = [];
  const omitted: string[] = [];
  let visibleCount = 0;
  let visibleChars = 0;
  let externalChars = 0;

  const pushVisible = (
    text: string,
    workingLanguage?: "en",
    dynamic?: boolean,
    sessionFrozen?: boolean,
  ): void => {
    visibleChars += text.length + (visibleCount > 0 ? 2 : 0);
    visibleCount += 1;
    const part: PromptTextPart = {
      text,
      ...(workingLanguage ? { workingLanguage } : {}),
      ...(dynamic ? { dynamic: true } : {}),
      ...(sessionFrozen ? { sessionFrozen: true } : {}),
    };
    if (dynamic) dynamicVisible.push(part);
    else staticVisible.push(part);
  };

  for (const part of required) {
    const text = part.text.trim();
    const external = part.external === true;
    if (external) externalChars += text.length;
    else if (text.length > 0)
      pushVisible(text, part.workingLanguage, part.dynamic, part.sessionFrozen);
    sections.push({
      id: part.id,
      tokens: estimateTokens(text, profile).tokens,
      chars: text.length,
      required: true,
      external,
      trimmed: false,
      omitted: false,
    });
  }

  const requiredChars = visibleChars + externalChars;
  const requiredTokens = sections.reduce((total, section) => total + section.tokens, 0);
  const overBudget = requiredChars > capChars || requiredTokens > capTokens;
  let remaining = Math.max(0, Math.floor((capChars - requiredChars) * scale));

  // Installed skills and servers stay visible, so room for their shortest form is kept aside.
  let reserved = optional.reduce((total, part) => total + (part.fit?.(0).length ?? 0), 0);

  for (const part of optional) {
    const text = part.text.trim();
    if (text.length === 0) {
      sections.push({
        id: part.id,
        tokens: 0,
        chars: 0,
        required: false,
        external: false,
        trimmed: false,
        omitted: false,
      });
      continue;
    }
    const separator = visibleCount > 0 ? 2 : 0;
    reserved -= part.fit?.(0).length ?? 0;
    const free = Math.max(0, remaining - reserved);
    if (text.length + separator <= free) {
      pushVisible(text, part.workingLanguage, part.dynamic, part.sessionFrozen);
      remaining -= text.length + separator;
      sections.push({
        id: part.id,
        tokens: estimateTokens(text, profile).tokens,
        chars: text.length,
        required: false,
        external: false,
        trimmed: false,
        omitted: false,
      });
      continue;
    }

    if (part.fit) {
      const kept = part.fit(Math.max(0, free - separator)).trim();
      pushVisible(kept, part.workingLanguage, part.dynamic, part.sessionFrozen);
      remaining = Math.max(0, remaining - kept.length - separator);
      trimmed.push(part.id);
      sections.push({
        id: part.id,
        tokens: estimateTokens(kept, profile).tokens,
        chars: kept.length,
        required: false,
        external: false,
        trimmed: true,
        omitted: false,
      });
      continue;
    }

    const room = free - separator - TRIMMED_MARKER_RESERVE;
    if (room >= MIN_TRIMMED_PART_CHARS) {
      const kept = text.slice(0, room);
      const marker = omissionMarker(text.length - kept.length);
      pushVisible(`${kept}${marker}`, part.workingLanguage, part.dynamic, part.sessionFrozen);
      remaining = Math.max(0, remaining - kept.length - marker.length - separator);
      trimmed.push(part.id);
      sections.push({
        id: part.id,
        tokens: estimateTokens(`${kept}${marker}`, profile).tokens,
        chars: kept.length + marker.length,
        required: false,
        external: false,
        trimmed: true,
        omitted: false,
      });
      continue;
    }

    omitted.push(part.id);
    sections.push({
      id: part.id,
      tokens: 0,
      chars: 0,
      required: false,
      external: false,
      trimmed: false,
      omitted: true,
    });
  }

  if (omitted.length > 0) {
    pushVisible(`<!-- prompt budget omitted: ${omitted.join(", ")} -->`, "en");
  }
  if (overBudget) {
    pushVisible(
      "<!-- prompt budget exceeded: required rules and tool schemas were kept whole -->",
      "en",
    );
  }

  const visible = [...staticVisible, ...dynamicVisible];
  const text = visible.map((part) => part.text).join("\n\n");
  const externalEstimate = parts
    .filter((part) => part.required === true && part.external === true)
    .reduce((total, part) => total + estimateTokens(part.text.trim(), profile).tokens, 0);

  return {
    text,
    blocks: visible,
    parts: sections,
    tokens: estimateTokens(text, profile).tokens + externalEstimate,
    visibleTokens: estimateTokens(text, profile).tokens,
    externalTokens: externalEstimate,
    trimmed,
    omitted,
    overBudget,
  };
}
