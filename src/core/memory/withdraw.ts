import type { Message } from "../types";
import type { MemoryReference } from "./command";
import { visibleMemory } from "./delivery";
import { memoryActive } from "./render";
import type { MemoryRecord } from "./types";

/**
 * Returns invalidation references for currently visible memory records that were
 * superseded, expired, or forgotten. Invalidation is append-only so earlier prompt
 * messages stay byte-identical and preserve the provider KV cache.
 */
export function staleMemoryReferences(
  records: readonly MemoryRecord[],
  messages: readonly Message[],
): MemoryReference[] {
  const current = new Map(records.map((record) => [record.id, record]));
  const stale: MemoryReference[] = [];
  for (const reference of visibleMemory(messages).values()) {
    if (reference.level === "invalidated" || reference.id.startsWith("catalog:")) continue;
    const record = current.get(reference.id);
    if (record && memoryActive(record) && record.revision === reference.revision) continue;
    const revision = record && !memoryActive(record) ? record.revision : reference.revision;
    stale.push({ id: reference.id, revision, level: "invalidated" });
  }
  return stale;
}
