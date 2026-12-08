import type { TwinDecision, TwinDelegateInput } from "../../shared/twin";
import type { TwinActivity } from "../../shared/twin-activity";
import type { AttachmentReference } from "../core/attachment-reference";
import { RepetitionLoopError } from "../core/loop/repetition";
import type { Command, ImagePart } from "../core/types";
import { TwinInferenceError } from "../twin/inference-error";

export type TwinImage = NonNullable<TwinDelegateInput["images"]>[number];
type TwinImageMediaType = TwinImage["mediaType"];
type TwinDelegatePhase = TwinDelegateInput["phase"];

export const PASSIVE_CHECKPOINT_TOOLS = new Set([
  "read",
  "glob",
  "grep",
  "lsp",
  "todo",
  "memory",
  "skill",
  "web_search",
  "web_fetch",
]);

const TWIN_IMAGE_TYPES = new Set<TwinImageMediaType>([
  "image/png",
  "image/jpeg",
  "image/webp",
  "image/gif",
  "image/avif",
]);
const MAX_TWIN_IMAGES = 2;
const MAX_TWIN_IMAGE_BYTES = 2 * 1024 * 1024;
const MAX_TWIN_IMAGE_BASE64 = 2_796_204;

function isTwinImageType(mediaType: string): mediaType is TwinImageMediaType {
  return TWIN_IMAGE_TYPES.has(mediaType as TwinImageMediaType);
}

export function isRepetitionError(error: unknown): boolean {
  if (error instanceof RepetitionLoopError) return true;
  if (error instanceof TwinInferenceError && error.cause instanceof RepetitionLoopError) {
    return true;
  }
  return false;
}

export function twinMessageText(decision: TwinDecision): string {
  const voice = decision.voice.trim();
  const instructions = decision.instructions.trim();
  if (!instructions || voice.includes(instructions)) return voice;
  return `${voice}\n\n${instructions}`;
}

export function finalSummaryText(summary: string, lastAssistant: string): string {
  const primary = summary.trim();
  const fallback = lastAssistant.trim();
  if (!primary) return fallback;
  if (!fallback || primary === fallback || primary.includes(fallback)) return primary;
  if (fallback.includes(primary)) return fallback;
  return `${primary}\n\n${fallback}`;
}

export function evidenceForFinalReview(evidence: readonly string[], summaryText: string): string[] {
  const trimmed = summaryText.trim();
  if (!trimmed || evidence.length === 0) return [...evidence];
  const last = evidence.at(-1);
  if (last?.startsWith("assistant: ")) {
    const snippet = last.slice("assistant: ".length).trim();
    if (snippet && (trimmed === snippet || trimmed.includes(snippet))) {
      return evidence.slice(0, -1);
    }
  }
  return [...evidence];
}

/** Tracks up to two recent verified image artifacts (<= 2 MiB each) for Twin visual review. */
export class TwinImageCollector {
  readonly #items: Array<{ sessionId: string; ref: AttachmentReference }> = [];

  clear(): void {
    this.#items.length = 0;
  }

  record(sessionId: string, refs?: readonly AttachmentReference[]): void {
    if (!refs?.length) return;
    for (const ref of refs) {
      if (!isTwinImageType(ref.mediaType) || ref.bytes > MAX_TWIN_IMAGE_BYTES) continue;
      const existing = this.#items.findIndex((item) => item.ref.id === ref.id);
      if (existing >= 0) this.#items.splice(existing, 1);
      this.#items.push({ sessionId, ref });
      while (this.#items.length > MAX_TWIN_IMAGES) this.#items.shift();
    }
  }

  async load(
    loadMedia?: (sessionId: string, refs: readonly AttachmentReference[]) => Promise<ImagePart[]>,
  ): Promise<TwinImage[]> {
    if (!loadMedia || this.#items.length === 0) return [];
    const loaded: TwinImage[] = [];
    for (const item of this.#items.slice(-MAX_TWIN_IMAGES)) {
      try {
        const parts = await loadMedia(item.sessionId, [item.ref]);
        const part = parts[0];
        if (
          !part ||
          !isTwinImageType(part.mediaType) ||
          part.data.length === 0 ||
          part.data.length > MAX_TWIN_IMAGE_BASE64
        )
          continue;
        loaded.push({
          mediaType: part.mediaType,
          data: part.data,
          ...(part.name ? { name: part.name } : {}),
        });
      } catch {
        // Missing or unreadable media must not fail a Twin review.
      }
    }
    return loaded;
  }
}

export function twinActivity(
  phase: TwinDelegatePhase,
  state: TwinActivity["state"],
  corrections: number,
  extra: Partial<Omit<TwinActivity, "phase" | "state" | "corrections">> = {},
): TwinActivity {
  return {
    phase,
    state,
    emotion: "calm",
    voice: "",
    instructions: "",
    entryIds: [],
    corrections,
    provider: "",
    model: "",
    ...extra,
  };
}

export async function dispatchTwinBargeIn(
  decision: TwinDecision,
  phase: TwinDelegatePhase,
  target: "main" | "worker",
  channels: {
    sessionId: () => string;
    sendToChat: (command: Command) => Promise<unknown>;
    sendToWorker?: (command: Command) => Promise<unknown>;
  },
): Promise<void> {
  const text = twinMessageText(decision);
  if (!text) return;
  if (phase === "checkpoint") {
    const send =
      target === "worker" && channels.sendToWorker ? channels.sendToWorker : channels.sendToChat;
    await send({ type: "queue.add", text, mode: "steer", actor: "twin" });
    return;
  }
  const sessionId = channels.sessionId();
  await channels.sendToChat({
    type: "run",
    ...(sessionId ? { sessionId } : {}),
    prompt: text,
    actor: "twin",
  });
}
