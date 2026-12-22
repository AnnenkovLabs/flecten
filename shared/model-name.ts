const ACRONYMS = new Set([
  "glm",
  "gpt",
  "llm",
  "ai",
  "api",
  "vl",
  "vlm",
  "moe",
  "it",
  "oss",
  "tts",
  "asr",
  "ocr",
  "sdk",
  "fp8",
  "fp16",
  "mxfp4",
  "awq",
  "gguf",
]);

/** Release stamps (20250929 or 2025-09-29) at the end name a snapshot, not a model. */
function withoutDate(parts: string[]): string[] {
  const tail = parts.slice(-3).join("-");
  if (parts.length > 3 && /^20\d{2}-\d{2}-\d{2}$/.test(tail)) return parts.slice(0, -3);
  if (parts.length > 1 && /^20\d{6}$/.test(parts.at(-1) ?? "")) return parts.slice(0, -1);
  return parts;
}

export function formatModelName(id: string): string {
  const raw = id.replace(/^~/, "").split("/").filter(Boolean).at(-1) ?? id;
  const parts = withoutDate(raw.split(/[-_\s]+/).filter(Boolean));
  const merged: string[] = [];
  for (const part of parts) {
    const last = merged.at(-1);
    if (
      /^\d$/.test(part) &&
      last &&
      /^(?:\d+(?:\.\d+)?|k\d+(?:\.\d+)?|v\d+(?:\.\d+)?)$/i.test(last)
    ) {
      merged[merged.length - 1] = `${last}.${part}`;
      continue;
    }
    merged.push(part);
  }
  return merged
    .map((part) => {
      const lower = part.toLowerCase();
      if (ACRONYMS.has(lower)) return lower.toUpperCase();
      if (/^v\d+(\.\d+)?$/i.test(part)) return part.toUpperCase();
      if (/^k\d+(\.\d+)?$/i.test(lower)) return `K${part.slice(1)}`;
      if (/^\d+(\.\d+)?$/.test(part)) return part;
      if (/^\d+b$/i.test(part)) return part.toUpperCase();
      if (/[A-Z]/.test(part)) return part;
      return `${lower.charAt(0).toUpperCase()}${lower.slice(1)}`;
    })
    .join(" ");
}
