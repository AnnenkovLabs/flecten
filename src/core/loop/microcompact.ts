import { mkdir } from "node:fs/promises";
import { join } from "node:path";
import {
  estimateTokens,
  PROFILE_4,
  pageStartIndex,
  toolOutputBudget,
  toolOutputClass,
} from "../../context";
import { markdownExcerpt } from "../../util/markdown";
import { redact } from "../../util/redact";
import { truncateMiddle } from "../../util/truncate";
import type { Message, ToolMessage } from "../types";

const KEEP_RECENT_TOOL_RESULTS = 6;
const KEEP_RECENT_IMAGE_TURNS = 2;
const PRUNE_THRESHOLD_TOKENS = 600;
const ERROR_PRUNE_THRESHOLD_TOKENS = 1_200;
export const PRUNE_PROTECT_TOKENS = 36_000;
export const PRUNE_MINIMUM_TOKENS = 20_000;
const PREVIEW_CHARS = 320;
const ERROR_PREVIEW_BYTES = 1_600;
const PREVIEW_ESTIMATE_TOKENS = Math.ceil((PREVIEW_CHARS + 160) / PROFILE_4.charsPerToken);
const ERROR_PREVIEW_ESTIMATE_TOKENS = Math.ceil(
  (ERROR_PREVIEW_BYTES + 160) / PROFILE_4.charsPerToken,
);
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
  /** Estimate reclaimable tokens without mutating messages or writing log files. */
  dryRun?: boolean;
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
    if (msg?.role !== "tool") continue;
    if (PROTECTED_TOOLS.has(msg.name)) continue;
    if (msg.content.startsWith(PRUNED_MARKER)) continue;
    const tokens = estimateTokens(msg.content, PROFILE_4).tokens;
    const threshold = msg.isError === true ? ERROR_PRUNE_THRESHOLD_TOKENS : PRUNE_THRESHOLD_TOKENS;
    if (tokens <= threshold) continue;
    const previewEstimate =
      msg.isError === true ? ERROR_PREVIEW_ESTIMATE_TOKENS : PREVIEW_ESTIMATE_TOKENS;
    const savedTokens = Math.max(0, tokens - previewEstimate);
    candidates.push({ index, savedTokens });
    reclaimableTokens += savedTokens;
  }

  if (reclaimableTokens < minimumTokens || options.dryRun) {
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
    const { memoryReferences: _m, moduleReferences: _mod, ...rest } = msg;
    const body =
      msg.isError === true
        ? truncateMiddle(msg.content, ERROR_PREVIEW_BYTES).text
        : `${msg.content.slice(0, PREVIEW_CHARS).trimEnd()}${msg.content.length > PREVIEW_CHARS ? "\n..." : ""}`;
    messages[index] = {
      ...rest,
      content: `${PRUNED_MARKER} earlier ${msg.name}${msg.isError === true ? " error" : ""} output trimmed to save context]\n${body}${pointer}`,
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

/**
 * Last-resort overflow shrink when standard compaction cannot split history (e.g., a single
 * oversized user/tool turn or provider tokenizer underestimation). Offloads images and trims
 * oversized tool/message bodies in place while writing full outputs to disk.
 */
export async function emergencyShrinkMessages(
  messages: Message[],
  logDir: string,
  targetMessageTokens: number,
): Promise<boolean> {
  const micro = await microcompactMessages(messages, logDir, {
    mode: "emergency",
    keepRecentTools: 0,
    keepRecentImages: 0,
    protectTokens: 0,
    minimumTokens: 0,
    offloadImages: true,
  });
  let changed = micro.prunedTools > 0 || micro.offloadedImages > 0;
  const currentTokens = () =>
    messages.reduce((sum, msg) => sum + estimateTokens(msg.content, PROFILE_4).tokens, 0);
  const goal = Math.max(512, Math.floor(targetMessageTokens));
  if (changed && currentTokens() <= goal) return true;

  // Trim largest message contents (tool outputs first, then user/assistant) to hit the target.
  const ranked = messages
    .map((msg, index) => ({
      index,
      role: msg.role,
      tokens: estimateTokens(msg.content, PROFILE_4).tokens,
    }))
    .filter((entry) => entry.tokens > 256)
    .sort((left, right) => {
      if (left.role === "tool" && right.role !== "tool") return -1;
      if (left.role !== "tool" && right.role === "tool") return 1;
      return right.tokens - left.tokens;
    });

  for (const entry of ranked) {
    const total = currentTokens();
    if (changed && total <= goal) break;
    const msg = messages[entry.index];
    if (!msg || msg.content.length <= 512) continue;
    const excess = Math.max(Math.floor(entry.tokens * 0.5), total - goal);
    const keepTokens = Math.max(128, entry.tokens - excess);
    const maxBytes = Math.max(400, Math.floor(keepTokens * PROFILE_4.charsPerToken));
    if (Buffer.byteLength(msg.content, "utf8") <= maxBytes) continue;
    let pointer = "";
    if (!msg.content.includes(FULL_OUTPUT_MARKER)) {
      const id = msg.role === "tool" ? msg.toolCallId : `overflow-${entry.index}`;
      const path = join(logDir, `${sanitizeId(id)}.log`);
      await mkdir(logDir, { recursive: true });
      await Bun.write(path, redact(msg.content));
      pointer = `\n\n[full output: ${path}]`;
    }
    const room = Math.max(240, maxBytes - Buffer.byteLength(pointer, "utf8"));
    const trimmed = `${truncateMiddle(msg.content, room).text}${pointer}`;
    if (trimmed.length >= msg.content.length) continue;
    messages[entry.index] = { ...msg, content: trimmed };
    changed = true;
  }
  return changed;
}

export interface ToolOutputBudgetInput {
  readonly contextWindow: number;
  readonly reserveTokens: number;
  readonly usedTokens: number;
  readonly pendingCalls?: number;
  readonly logDir: string;
}

/** Start of the trailing tool batch after the last assistant message on the current page. */
export function trailingToolBatchStart(messages: readonly Message[]): number {
  const pageStart = pageStartIndex(messages);
  for (let index = messages.length - 1; index >= pageStart; index -= 1) {
    if (messages[index]?.role === "assistant") return index + 1;
  }
  return pageStart;
}

/** Trim oversized trailing-batch tool results (including errors) to their token budget. */
export async function budgetPageToolOutputs(
  messages: Message[],
  context: ToolOutputBudgetInput,
  seen: WeakSet<Message>,
): Promise<number> {
  const start = trailingToolBatchStart(messages);
  const indexes: number[] = [];
  for (let index = start; index < messages.length; index += 1) {
    const message = messages[index];
    if (message?.role !== "tool" || seen.has(message)) continue;
    indexes.push(index);
  }
  if (indexes.length === 0) return 0;

  let trimmed = 0;
  let usedTokens = Math.max(0, context.usedTokens);
  let remainingCalls = Math.max(1, context.pendingCalls ?? indexes.length);
  for (const index of indexes) {
    const message = messages[index];
    if (message?.role !== "tool") continue;
    seen.add(message);
    const budget = toolOutputBudget(
      { ...context, usedTokens, pendingCalls: remainingCalls },
      toolOutputClass(message.name),
    );
    const currentTokens = estimateTokens(message.content, PROFILE_4).tokens;
    if (currentTokens <= budget.tokens) {
      usedTokens += currentTokens;
      remainingCalls = Math.max(1, remainingCalls - 1);
      continue;
    }
    const next = await trimToolMessageToBudget(message, budget.chars, context.logDir);
    seen.add(next);
    messages[index] = next;
    usedTokens += estimateTokens(next.content, PROFILE_4).tokens;
    remainingCalls = Math.max(1, remainingCalls - 1);
    trimmed += 1;
  }
  return trimmed;
}

/** Trim one oversized tool result to its character budget while preserving its full log on disk. */
export async function trimToolMessageToBudget(
  message: ToolMessage,
  maxChars: number,
  logDir: string,
): Promise<ToolMessage> {
  let suffix = "";
  if (!message.content.includes(FULL_OUTPUT_MARKER)) {
    const path = join(logDir, `${sanitizeId(message.toolCallId)}.log`);
    await mkdir(logDir, { recursive: true });
    await Bun.write(path, redact(message.content));
    suffix = `\n\n[full output: ${path}]`;
  }
  const room = Math.max(0, maxChars - suffix.length);
  const heading = message.isError === true ? "Tool error excerpt" : "Tool result excerpt";
  const preview =
    markdownExcerpt(heading, [["Tool", message.name]], message.content, room) ||
    truncateMiddle(message.content, Math.max(160, room)).text;
  const { memoryReferences: _references, moduleReferences: _modules, ...retained } = message;
  return { ...retained, content: `${preview}${suffix}` };
}
