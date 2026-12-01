import { mkdir } from "node:fs/promises";
import { join } from "node:path";
import { estimateTokens, PROFILE_4 } from "../../context";
import { redact } from "../../util/redact";
import type { Message } from "../types";

const KEEP_RECENT_TOOL_RESULTS = 6;
const KEEP_RECENT_IMAGE_TURNS = 2;
const PRUNE_THRESHOLD_TOKENS = 600;
export const PRUNE_PROTECT_TOKENS = 36_000;
export const PRUNE_MINIMUM_TOKENS = 20_000;
const PREVIEW_CHARS = 320;
const PREVIEW_ESTIMATE_TOKENS = Math.ceil((PREVIEW_CHARS + 160) / PROFILE_4.charsPerToken);
const FULL_OUTPUT_MARKER = "[full output: ";
const PRUNED_MARKER = "[microcompacted:";
const PROTECTED_TOOLS = new Set(["skill", "context", "memory", "todo"]);

function sanitizeId(id: string): string {
  let out = "";
  for (const ch of id) {
    const code = ch.charCodeAt(0);
    const ok =
      (code >= 48 && code <= 57) ||
      (code >= 65 && code <= 90) ||
      (code >= 97 && code <= 122) ||
      ch === "_" ||
      ch === "-";
    out += ok ? ch : "_";
    if (out.length >= 120) break;
  }
  return out || "call";
}

export interface MicrocompactResult {
  readonly prunedTools: number;
  readonly offloadedImages: number;
  readonly reclaimableTokens: number;
  readonly prunedTokens: number;
}

export interface MicrocompactOptions {
  keepRecentTools?: number;
  keepRecentImages?: number;
  offloadImages?: boolean;
  mode?: "proactive" | "emergency";
  protectTokens?: number;
  minimumTokens?: number;
}

/**
 * Cheap pre-compaction pass without calling an LLM:
 * 1. Protects the newest `keepRecentTools` (6) tool results AND at least `protectTokens`
 *    (36,000 in proactive mode) of recent tool results.
 * 2. In proactive mode, only mutates history if `reclaimableTokens >= minimumTokens` (20,000),
 *    preventing per-turn KV-cache thrashing oscillation.
 * 3. Offloads images from older user turns into text placeholders when over budget.
 */
export async function microcompactMessages(
  messages: Message[],
  logDir: string,
  options: MicrocompactOptions = {},
): Promise<MicrocompactResult> {
  const keepTools = options.keepRecentTools ?? KEEP_RECENT_TOOL_RESULTS;
  const keepImages = options.keepRecentImages ?? KEEP_RECENT_IMAGE_TURNS;
  const mode = options.mode ?? "emergency";
  const protectTokens = options.protectTokens ?? (mode === "proactive" ? PRUNE_PROTECT_TOKENS : 0);
  const minimumTokens = options.minimumTokens ?? (mode === "proactive" ? PRUNE_MINIMUM_TOKENS : 0);
  const toolIndexes: number[] = [];
  const imageIndexes: number[] = [];

  for (let i = 0; i < messages.length; i += 1) {
    const msg = messages[i];
    if (!msg) continue;
    if (msg.role === "tool") toolIndexes.push(i);
    else if (msg.role === "user" && msg.images && msg.images.length > 0) imageIndexes.push(i);
  }

  const protectedTools = new Set<number>();
  let protectedTokenSum = 0;
  for (let k = toolIndexes.length - 1; k >= 0; k -= 1) {
    const index = toolIndexes[k];
    if (index === undefined) continue;
    const msg = messages[index];
    const tokens = msg?.role === "tool" ? estimateTokens(msg.content, PROFILE_4).tokens : 0;
    const withinCount = toolIndexes.length - k <= keepTools;
    if (withinCount || protectedTokenSum < protectTokens) {
      protectedTools.add(index);
      protectedTokenSum += tokens;
    }
  }

  const candidates: Array<{ index: number; savedTokens: number }> = [];
  let reclaimableTokens = 0;
  for (const index of toolIndexes) {
    if (protectedTools.has(index)) continue;
    const msg = messages[index];
    if (msg?.role !== "tool" || msg.isError === true) continue;
    if (PROTECTED_TOOLS.has(msg.name)) continue;
    if (msg.content.startsWith(PRUNED_MARKER)) continue;
    const tokens = estimateTokens(msg.content, PROFILE_4).tokens;
    if (tokens <= PRUNE_THRESHOLD_TOKENS) continue;
    const savedTokens = Math.max(0, tokens - PREVIEW_ESTIMATE_TOKENS);
    candidates.push({ index, savedTokens });
    reclaimableTokens += savedTokens;
  }

  if (reclaimableTokens < minimumTokens) {
    return { prunedTools: 0, offloadedImages: 0, reclaimableTokens, prunedTokens: 0 };
  }

  let prunedTools = 0;
  let prunedTokens = 0;
  for (const { index, savedTokens } of candidates) {
    const msg = messages[index];
    if (msg?.role !== "tool") continue;

    let pointer = "";
    if (!msg.content.includes(FULL_OUTPUT_MARKER)) {
      const path = join(logDir, `${sanitizeId(msg.toolCallId)}.log`);
      await mkdir(logDir, { recursive: true });
      await Bun.write(path, redact(msg.content));
      pointer = `\n[full output: ${path}]`;
    } else {
      const markerAt = msg.content.lastIndexOf(FULL_OUTPUT_MARKER);
      const endAt = msg.content.indexOf("]", markerAt);
      if (markerAt >= 0 && endAt > markerAt) {
        pointer = `\n${msg.content.slice(markerAt, endAt + 1)}`;
      }
    }
    const preview = msg.content.slice(0, PREVIEW_CHARS).trimEnd();
    const { memoryReferences: _m, moduleReferences: _mod, ...rest } = msg;
    messages[index] = {
      ...rest,
      content: `${PRUNED_MARKER} earlier ${msg.name} output trimmed to save context]\n${preview}${msg.content.length > PREVIEW_CHARS ? "\n..." : ""}${pointer}`,
    };
    prunedTools += 1;
    prunedTokens += savedTokens;
  }

  let offloadedImages = 0;
  if (options.offloadImages !== false && imageIndexes.length > keepImages) {
    const protectedImages = new Set(imageIndexes.slice(imageIndexes.length - keepImages));
    for (const index of imageIndexes) {
      if (protectedImages.has(index)) continue;
      const msg = messages[index];
      if (msg?.role !== "user" || !msg.images || msg.images.length === 0) continue;
      const count = msg.images.length;
      const { images: _dropped, ...rest } = msg;
      const note = `[${count} earlier image(s) offloaded to preserve context; re-read if needed]`;
      messages[index] = {
        ...rest,
        content: msg.content.trim().length > 0 ? `${msg.content}\n\n${note}` : note,
      };
      offloadedImages += count;
    }
  }

  return { prunedTools, offloadedImages, reclaimableTokens, prunedTokens };
}
