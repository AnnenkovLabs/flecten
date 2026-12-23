import { createHash } from "node:crypto";
import { isObject } from "../util/json";
import { TransportError } from "./transport";

/**
 * Newer Claude models refuse earlier thinking once `system`, `tools` or a message before it changed.
 * The error has no code of its own, and the documentation says to recognize it by these words:
 * https://platform.claude.com/docs/en/build-with-claude/preserved-thinking/fix-bound-to-a-different-conversation
 */
const REFUSAL = "The block is bound to a different conversation";
const MAX_REFUSED = 20_000;

/** Thinking an API refused, by hash: it stays invalid on every later request. */
// shortcut: held in memory, so after a restart one refused request finds it again; store it with
// the chat if that extra request matters.
const refused = new Set<string>();

function hashOf(block: unknown): string | undefined {
  if (!isObject(block)) return undefined;
  const proof =
    block.type === "thinking"
      ? block.signature
      : block.type === "redacted_thinking"
        ? block.data
        : undefined;
  return typeof proof === "string"
    ? createHash("sha256").update(proof).digest("base64")
    : undefined;
}

export function thinkingRefused(block: unknown): boolean {
  if (!refused.size) return false;
  const hash = hashOf(block);
  return hash !== undefined && refused.has(hash);
}

/** Notes the thinking of a refused request. True when the same request without it can work. */
export function refuseThinking(error: unknown, body: Record<string, unknown>): boolean {
  if (!(error instanceof TransportError) || error.status !== 400) return false;
  if (!error.bodyText.includes(REFUSAL) || !Array.isArray(body.messages)) return false;
  const before = refused.size;
  for (const message of body.messages) {
    if (!isObject(message) || !Array.isArray(message.content)) continue;
    for (const block of message.content) {
      const hash = hashOf(block);
      if (hash) refused.add(hash);
    }
  }
  const added = refused.size > before;
  for (const oldest of refused) {
    if (refused.size <= MAX_REFUSED) break;
    refused.delete(oldest);
  }
  return added;
}
