import { z } from "zod";
import {
  TwinAreaSchema,
  type TwinCandidate,
  TwinCandidateSchema,
  TwinReactionSchema,
} from "../../shared/twin";
import type { StructuredOutputFormat } from "../config/schema";
import { memoryDigest, safeMemoryText } from "../core/memory/sources";
import type { SourceMessage } from "./sources";

const strings = { type: "array", items: { type: "string" } } as const;
const string = { type: "string" } as const;

export const TWIN_EXTRACTION_FORMAT: StructuredOutputFormat = {
  name: "twin_extraction",
  strict: true,
  schema: {
    type: "object",
    properties: {
      candidates: {
        type: "array",
        items: {
          type: "object",
          properties: {
            layer: { type: "string", enum: ["case", "pattern", "rule"] },
            type: string,
            subtype: string,
            reaction: { type: "string", enum: ["anger", "calm", "like", "delight"] },
            strength: { type: "integer", minimum: 1, maximum: 3 },
            voice: string,
            summary: string,
            content: string,
            appliesWhen: string,
            before: string,
            after: string,
            basis: strings,
            contradicts: strings,
            evidence: {
              type: "array",
              items: {
                type: "object",
                properties: { sourceMessageId: string, quote: string },
                required: ["sourceMessageId", "quote"],
                additionalProperties: false,
              },
            },
          },
          required: [
            "layer",
            "type",
            "subtype",
            "reaction",
            "strength",
            "voice",
            "summary",
            "content",
            "appliesWhen",
            "before",
            "after",
            "basis",
            "contradicts",
            "evidence",
          ],
          additionalProperties: false,
        },
      },
    },
    required: ["candidates"],
    additionalProperties: false,
  },
};

const proposed = z
  .object({
    layer: z.enum(["case", "pattern", "rule"]).default("case"),
    type: z.string().max(60).default(""),
    subtype: z.string().max(60).default(""),
    reaction: TwinReactionSchema,
    strength: z.number().int().min(1).max(3),
    voice: z.string().max(600).default(""),
    summary: z.string().min(1).max(300),
    content: z.string().min(1).max(2000),
    appliesWhen: z.string().min(1).max(300),
    before: z.string().max(2000).default(""),
    after: z.string().max(2000).default(""),
    basis: z.array(z.string().max(100)).max(12).default([]),
    contradicts: z.array(z.string().max(100)).max(12).default([]),
    evidence: z
      .array(
        z
          .object({ sourceMessageId: z.string().min(1), quote: z.string().min(1).max(4000) })
          .strict(),
      )
      .min(1)
      .max(4),
  })
  .strict();
export const extraction = z.object({ candidates: z.array(proposed).max(16) }).strict();
type Proposed = z.infer<typeof proposed>;

function normalizeWhitespace(value: string): string {
  return value
    .replaceAll("\r", " ")
    .replaceAll("\n", " ")
    .replaceAll("\t", " ")
    .split(" ")
    .filter(Boolean)
    .join(" ");
}

function matchSourceQuote(
  batch: readonly SourceMessage[],
  sourceMessageId: string,
  quote: string,
): { source: SourceMessage; quote: string } | undefined {
  const byId = batch.find((message) => message.id === sourceMessageId);
  if (byId?.text.includes(quote)) return { source: byId, quote };
  const normQuote = normalizeWhitespace(quote);
  if (normQuote.length < 4) return undefined;
  if (byId && normalizeWhitespace(byId.text).includes(normQuote))
    return { source: byId, quote: byId.text.slice(0, 4000) };
  const fallback = batch.find(
    (message) =>
      message.text.includes(quote) || normalizeWhitespace(message.text).includes(normQuote),
  );
  if (!fallback) return undefined;
  return {
    source: fallback,
    quote: fallback.text.includes(quote) ? quote : fallback.text.slice(0, 4000),
  };
}

/**
 * A pattern needs the same thing in at least two different sessions. Anything less is what it
 * was: one case. The model cannot argue its way past this.
 */
function earnedLayer(
  candidate: Proposed,
  sessions: ReadonlySet<string>,
  known: ReadonlyMap<string, TwinCandidate>,
): Pick<TwinCandidate, "layer" | "basis"> {
  if (candidate.layer !== "pattern") return { layer: candidate.layer, basis: [] };
  const basis = [...new Set(candidate.basis)].filter((id) => known.get(id)?.layer === "case");
  const seen = new Set([
    ...sessions,
    ...basis.flatMap((id) => known.get(id)?.evidence.map((item) => item.sessionId) ?? []),
  ]);
  return basis.length > 0 && seen.size >= 2
    ? { layer: "pattern", basis }
    : { layer: "case", basis: [] };
}

export interface AcceptedExtraction {
  candidates: TwinCandidate[];
  retired: string[];
}

/** Keeps only what a real quote supports. Throws when a lone candidate invented its evidence. */
export function acceptExtraction(
  value: unknown,
  batch: readonly SourceMessage[],
  known: readonly TwinCandidate[],
  secrets: readonly string[],
  strict: boolean,
): AcceptedExtraction {
  const parsed = extraction.parse(value);
  const byId = new Map(known.map((entry) => [entry.id, entry]));
  const accepted: AcceptedExtraction = { candidates: [], retired: [] };
  for (const candidate of parsed.candidates) {
    const matched = candidate.evidence.flatMap((item) => {
      const match = matchSourceQuote(batch, item.sourceMessageId, item.quote);
      return match ? [match] : [];
    });
    if (matched.length === 0) {
      if (strict && parsed.candidates.length === 1)
        throw new Error(
          "Twin returned a quote that does not occur in its named user source. No candidates were saved.",
        );
      continue;
    }
    const evidence = matched.map(({ source, quote }) => ({
      sourceId: source.sourceId,
      sessionId: source.sessionId,
      reference: source.reference,
      digest: source.digest,
      quote,
      ...(source.precedingAssistant ? { precedingAssistant: source.precedingAssistant } : {}),
    }));
    const { type, subtype, contradicts, layer: _layer, basis: _basis, ...rest } = candidate;
    const area = type.trim()
      ? TwinAreaSchema.parse({ type, ...(subtype.trim() ? { subtype } : {}) })
      : undefined;
    const earned = earnedLayer(
      candidate,
      new Set(matched.map(({ source }) => source.sessionId)),
      byId,
    );
    const body = { ...rest, ...earned, ...(area ? { area } : {}), evidence };
    const entry = TwinCandidateSchema.parse({
      ...body,
      id: memoryDigest(JSON.stringify(body)).slice(0, 40),
    });
    if (safeMemoryText(JSON.stringify(entry), secrets) !== JSON.stringify(entry)) continue;
    accepted.candidates.push(entry);
    accepted.retired.push(
      ...contradicts.filter((id) => {
        const layer = byId.get(id)?.layer;
        return layer === "pattern" || layer === "hint";
      }),
    );
  }
  return accepted;
}
