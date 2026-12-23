import { dashSlug, isDigits } from "../util/text";

// Only these product lines permit moving the version. Unknown names, other token
// permutations and release channels must never acquire capabilities by fuzzy match.
const TIERS = new Map<string, string[]>([
  ["gemini", ["flash", "pro"]],
  ["claude", ["opus", "sonnet", "haiku", "fable", "mythos"]],
  ["gpt", ["mini", "nano", "pro", "codex", "astra", "sol", "luna", "terra"]],
  ["qwen", ["flash", "plus", "max", "coder"]],
  ["deepseek", ["flash", "pro"]],
  ["glm", ["flash", "air", "turbo"]],
  ["kimi", ["code", "pro"]],
]);

function versionPart(value: string | undefined): value is string {
  return value !== undefined && value.length <= 2 && isDigits(value);
}

/** Accept family-version-tier and family-tier-version; retain every trailing qualifier. */
export function versionOrderKey(leaf: string): string | undefined {
  // Do not turn routing punctuation or unsupported characters into interchangeable separators.
  for (const char of leaf) {
    if (!(char >= "a" && char <= "z") && !isDigits(char) && !"-_. ".includes(char))
      return undefined;
  }
  const parts = dashSlug(leaf).split("-");
  const head = parts.shift() ?? "";
  // Qwen3.8 is also written Qwen-3.8. Do not merge digits across a separator.
  let end = head.length;
  while (end > 0 && isDigits(head.slice(end - 1, end))) end--;
  const family = head.slice(0, end);
  const tiers = TIERS.get(family);
  if (!tiers) return undefined;
  if (end < head.length) parts.unshift(head.slice(end));

  const tierFirst = tiers.includes(parts[0] ?? "");
  const firstTier = tierFirst ? parts.shift() : undefined;
  const lite = family === "gemini" && firstTier === "flash" && parts[0] === "lite";
  if (lite) parts.shift();
  const major = parts.shift() ?? "";
  const marker = family === "deepseek" ? "v" : family === "kimi" ? "k" : "";
  if (!versionPart(major.startsWith(marker) ? major.slice(marker.length) : major)) return undefined;
  const minor = versionPart(parts[0]) ? parts.shift() : "";
  const tier = firstTier ?? parts.shift();
  if (!tier || !tiers.includes(tier)) return undefined;
  if (lite) parts.unshift("lite");
  return [family, major, minor, tier, ...parts].join("/");
}
