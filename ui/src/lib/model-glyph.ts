import {
  ANGRY_MODIFIERS,
  ANGRY_PHRASES,
  ANGRY_PREFIXES,
  FIRST_PARTY_PROVIDER_LOGOS,
  NAMESPACE_LOGOS,
  PHRASE_LOGOS,
  TOKEN_LOGOS,
} from "./model-glyph-catalog";
import { MODEL_LOGO_IDS } from "./model-logos.generated";
import { resolveProviderLogo } from "./provider-glyph";
import type { ModelInfo, ProviderInfo } from "./types";

function isAsciiLetter(code: number): boolean {
  return code >= 97 && code <= 122;
}

function isAsciiDigit(code: number): boolean {
  return code >= 48 && code <= 57;
}

function tokenize(text: string): string[] {
  const tokens: string[] = [];
  let current = "";
  for (let index = 0; index < text.length; index += 1) {
    const code = text.charCodeAt(index);
    if (isAsciiLetter(code) || isAsciiDigit(code)) {
      current += text[index];
    } else if (current.length > 0) {
      tokens.push(current);
      current = "";
    }
  }
  if (current.length > 0) tokens.push(current);
  return tokens;
}

/** Extracts the leading letters when directly followed by digits: `qwen3` -> `qwen`, `hy4` -> `hy`. */
function alphaBeforeDigits(token: string): string | undefined {
  let letters = 0;
  while (letters < token.length && isAsciiLetter(token.charCodeAt(letters))) letters += 1;
  if (letters < 2 || letters >= token.length) return undefined;
  return isAsciiDigit(token.charCodeAt(letters)) ? token.slice(0, letters) : undefined;
}

function verified(logo: string | undefined): string | undefined {
  return logo !== undefined && MODEL_LOGO_IDS.has(logo) ? logo : undefined;
}

function matchTokens(tokens: string[]): string | undefined {
  for (let index = 0; index + 1 < tokens.length; index += 1) {
    const pair = PHRASE_LOGOS[`${tokens[index]} ${tokens[index + 1]}`];
    if (pair !== undefined) return verified(pair);
  }
  for (const token of tokens) {
    const exact = TOKEN_LOGOS[token];
    if (exact !== undefined) return verified(exact);
    const stem = alphaBeforeDigits(token);
    if (stem !== undefined) {
      const stemmed = TOKEN_LOGOS[stem];
      if (stemmed !== undefined) return verified(stemmed);
    }
  }
  return undefined;
}

function cleanCandidate(raw: string): string {
  let text = raw.trim().toLowerCase();
  if (text.startsWith("~")) text = text.slice(1);
  const at = text.indexOf("@");
  if (at > 0) text = text.slice(0, at);
  return text;
}

function matchIdentifier(raw: string): string | undefined {
  const cleaned = cleanCandidate(raw);
  if (cleaned.length === 0) return undefined;
  const segments = cleaned.split("/").filter((segment) => segment.length > 0);
  const leaf = segments.at(-1);
  if (leaf === undefined) return undefined;

  // Match the model leaf first so `google/gemma-3` gets Gemma and `anthropic/claude-4` gets Claude.
  const leafWithoutVariant = leaf.split(":")[0] ?? leaf;
  const fromLeaf = matchTokens(tokenize(leafWithoutVariant));
  if (fromLeaf !== undefined) return fromLeaf;

  // Check explicit org namespaces before `/` (from innermost to outermost).
  for (let index = segments.length - 2; index >= 0; index -= 1) {
    const segment = segments[index];
    if (segment === undefined) continue;
    const fromNs = verified(NAMESPACE_LOGOS[segment]);
    if (fromNs !== undefined) return fromNs;
  }

  // Handle dot-prefixed cloud model IDs like `us.anthropic.claude-sonnet-4-5-v1:0`.
  const dotParts = leafWithoutVariant.split(".");
  for (const part of dotParts) {
    const fromDot = verified(NAMESPACE_LOGOS[part]);
    if (fromDot !== undefined) return fromDot;
  }
  return undefined;
}

function hasAngryModifier(candidates: readonly (string | undefined)[]): boolean {
  for (const candidate of candidates) {
    if (typeof candidate !== "string" || candidate.trim().length === 0) continue;
    for (const segment of cleanCandidate(candidate).split("/")) {
      let previous: string | undefined;
      for (const token of tokenize(segment)) {
        if (ANGRY_MODIFIERS.has(token)) return true;
        if (previous !== undefined && ANGRY_PHRASES.has(`${previous} ${token}`)) return true;
        if (ANGRY_PREFIXES.some((prefix) => token.startsWith(prefix))) return true;
        previous = token;
      }
    }
  }
  return false;
}

export function resolveModelLogo(
  modelId: string,
  model?: Pick<ModelInfo, "name" | "apiId" | "canonicalId"> | undefined,
  provider?: Pick<ProviderInfo, "id" | "baseUrl"> | undefined,
): string | undefined {
  const candidates = [model?.canonicalId, modelId, model?.apiId, model?.name];
  let resolved: string | undefined;
  for (const candidate of candidates) {
    if (typeof candidate !== "string" || candidate.trim().length === 0) continue;
    const matched = matchIdentifier(candidate);
    if (matched !== undefined) {
      resolved = matched;
      break;
    }
  }
  if (resolved === undefined && provider !== undefined) {
    const providerLogo = resolveProviderLogo(provider.id, provider.baseUrl);
    if (providerLogo !== undefined) {
      resolved = verified(FIRST_PARTY_PROVIDER_LOGOS[providerLogo]);
    }
  }
  if (resolved === undefined) return undefined;
  const tinted = verified(`${resolved}-angry`);
  return tinted !== undefined && hasAngryModifier(candidates) ? tinted : resolved;
}

export function modelLogoUrl(logo: string): string {
  return `model-logos/${encodeURIComponent(logo)}.svg`;
}
