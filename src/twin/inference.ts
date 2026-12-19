import learnPrompt from "../../prompts/twin-learn.md" with { type: "text" };
import type { TwinCandidate, TwinSnapshot, TwinTraceStep } from "../../shared/twin";
import { markdownData } from "../util/markdown";
import { type AcceptedExtraction, acceptExtraction, TWIN_EXTRACTION_FORMAT } from "./extraction";
import { checked, type InferenceTarget, infer } from "./inference-core";
import { TwinInferenceError } from "./inference-error";
import { areaIndex } from "./library-view";
import type { SourceMessage } from "./sources";
import type { TwinToolOptions } from "./tools";

export type { InferenceTarget };

const LEARNING_BATCH_CHARS = 80_000;
const LEARNING_BATCH_MESSAGES = 120;

const messageSize = (message: SourceMessage): number =>
  message.text.length +
  (message.precedingAssistant?.length ?? 0) +
  (message.before?.length ?? 0) +
  (message.after?.length ?? 0);

function chunkMessages(messages: readonly SourceMessage[]): SourceMessage[][] {
  if (messages.length <= LEARNING_BATCH_MESSAGES) {
    const totalChars = messages.reduce((sum, msg) => sum + messageSize(msg), 0);
    if (totalChars <= LEARNING_BATCH_CHARS) return [Array.from(messages)];
  }
  const batches: SourceMessage[][] = [];
  let current: SourceMessage[] = [];
  let chars = 0;
  for (const msg of messages) {
    const size = messageSize(msg);
    if (
      current.length > 0 &&
      (current.length >= LEARNING_BATCH_MESSAGES || chars + size > LEARNING_BATCH_CHARS)
    ) {
      batches.push(current);
      current = [];
      chars = 0;
    }
    current.push(msg);
    chars += size;
  }
  if (current.length > 0) batches.push(current);
  return batches;
}

function mergeUsage(
  left: TwinSnapshot["training"]["usage"],
  right: TwinSnapshot["training"]["usage"],
  isFirst = false,
): TwinSnapshot["training"]["usage"] {
  if (isFirst) return right;
  const charges = [...(left.charges ?? []), ...(right.charges ?? [])];
  const hasCost = left.costUsd !== undefined && right.costUsd !== undefined;
  return {
    input: left.input + right.input,
    output: left.output + right.output,
    cached: left.cached + right.cached,
    ...(hasCost ? { costUsd: (left.costUsd ?? 0) + (right.costUsd ?? 0) } : {}),
    ...(charges.length ? { charges } : {}),
    ...((left.missingRequests ?? 0) + (right.missingRequests ?? 0) > 0
      ? { missingRequests: (left.missingRequests ?? 0) + (right.missingRequests ?? 0) }
      : {}),
  };
}

const KNOWN_ENTRIES = 240;

function buildLearnPayload(
  batch: readonly SourceMessage[],
  known: readonly TwinCandidate[],
): string {
  return [
    markdownData("Types in use", [], areaIndex(known) || "None yet."),
    markdownData(
      "Library entries",
      [["Shown", `${Math.min(known.length, KNOWN_ENTRIES)} of ${known.length}`]],
      JSON.stringify(
        known.slice(-KNOWN_ENTRIES).map(({ id, layer, area, summary, appliesWhen }) => ({
          id,
          layer,
          ...(area ?? {}),
          summary,
          appliesWhen,
        })),
      ),
    ),
    ...batch.flatMap((message) => [
      ...(message.precedingAssistant
        ? [markdownData("What I was told before I wrote", [], message.precedingAssistant)]
        : []),
      ...(message.before ? [markdownData("What the agent had done", [], message.before)] : []),
      markdownData(
        "My message",
        [
          ["Source message ID", message.id],
          ["Reference", message.reference],
        ],
        message.text,
      ),
      ...(message.after ? [markdownData("What it did after my message", [], message.after)] : []),
    ]),
  ].join("\n\n");
}

export async function learn(
  target: InferenceTarget,
  messages: SourceMessage[],
  existing: TwinCandidate[],
  secrets: readonly string[],
  signal: AbortSignal,
  toolOptions?: TwinToolOptions,
  onTrace?: (step: TwinTraceStep) => void,
  onBatchCommitted?: (batch: {
    candidates: TwinCandidate[];
    retired: string[];
    processedDigests: string[];
    usage: TwinSnapshot["training"]["usage"];
    batchIndex: number;
    totalBatches: number;
  }) => Promise<void> | void,
) {
  const batches = chunkMessages(messages);
  let totalUsage: TwinSnapshot["training"]["usage"] = { input: 0, output: 0, cached: 0 };
  const allCandidates: TwinCandidate[] = [];
  const retired: string[] = [];
  const processedDigests: string[] = [];
  const knownSummaries = [...existing];
  for (let batchIndex = 0; batchIndex < batches.length; batchIndex++) {
    signal.throwIfAborted();
    const batch = batches[batchIndex] ?? [];
    if (batches.length > 1)
      onTrace?.({
        id: `batch-${batchIndex}`,
        kind: "batch",
        label: `Batch ${batchIndex + 1} / ${batches.length}`,
        detail: `${batch.length} items`,
        status: "running",
      });
    const data = buildLearnPayload(batch, knownSummaries);
    let result: Awaited<ReturnType<typeof infer>>;
    try {
      result = await infer(
        target,
        learnPrompt,
        data,
        signal,
        [],
        toolOptions,
        onTrace,
        TWIN_EXTRACTION_FORMAT,
      );
    } catch (error) {
      if (signal.aborted) throw error;
      if (error instanceof TwinInferenceError) {
        totalUsage = mergeUsage(totalUsage, error.usage, batchIndex === 0);
      }
      if (batches.length === 1) throw error;
      onTrace?.({
        id: `batch-${batchIndex}`,
        kind: "batch",
        label: `Batch ${batchIndex + 1} / ${batches.length}`,
        detail: error instanceof Error ? error.message.slice(0, 140) : "Skipped malformed batch",
        status: "error",
      });
      continue;
    }
    totalUsage = mergeUsage(totalUsage, result.usage, batchIndex === 0);
    let accepted: AcceptedExtraction;
    try {
      accepted = checked(target, totalUsage, () =>
        acceptExtraction(result.value, batch, knownSummaries, secrets, batches.length === 1),
      );
    } catch (error) {
      if (batches.length === 1) throw error;
      onTrace?.({
        id: `batch-${batchIndex}`,
        kind: "batch",
        label: `Batch ${batchIndex + 1} / ${batches.length}`,
        detail: error instanceof Error ? error.message.slice(0, 140) : "Skipped invalid batch",
        status: "error",
      });
      continue;
    }
    const batchDigests = batch.map((msg) => msg.digest);
    processedDigests.push(...batchDigests);
    for (const item of accepted.candidates) {
      if (!allCandidates.some((c) => c.id === item.id)) {
        allCandidates.push(item);
        knownSummaries.push(item);
      }
    }
    retired.push(...accepted.retired);
    await onBatchCommitted?.({
      candidates: accepted.candidates,
      retired: accepted.retired,
      processedDigests: batchDigests,
      usage: totalUsage,
      batchIndex,
      totalBatches: batches.length,
    });
    if (batches.length > 1)
      onTrace?.({
        id: `batch-${batchIndex}`,
        kind: "batch",
        label: `Batch ${batchIndex + 1} / ${batches.length}`,
        detail: `${batch.length} items · +${accepted.candidates.length}`,
        status: "done",
      });
  }
  return { candidates: allCandidates, retired, processedDigests, usage: totalUsage };
}
