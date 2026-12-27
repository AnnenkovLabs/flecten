import { z } from "zod";
import {
  type AtlasBoardMeta,
  AtlasBoardSchema,
  type AtlasCard,
  AtlasDocumentSchema,
  AtlasPathSchema,
  AtlasProposalSchema,
  AtlasSearchHitSchema,
  AtlasSpaceSchema,
  AtlasTrashItemSchema,
  AtlasTreeSchema,
  AtlasUnfinishedSchema,
  type AtlasSpace as LocalSpace,
} from "../../../../shared/atlas";
import { requestAgent } from "../desktop";
import type { KanbanState } from "../kanban/types";

/** "server" is the personal space of the linked server; the core routes it over the link. */
export type AtlasSpace = LocalSpace | "server";
type Location = { space: AtlasSpace; path: string };
type Input = {
  "atlas.tree": { space: AtlasSpace };
  "atlas.read": Location;
  "atlas.write": Location & { text: string; expectedRevision: string | null };
  "atlas.move": { space: AtlasSpace; from: string; to: string };
  "atlas.delete": Location;
  "atlas.trash.list": { space: AtlasSpace };
  "atlas.trash.restore": { space: AtlasSpace; id: string };
  "atlas.search": { space?: AtlasSpace; query: string; limit?: number };
  "atlas.link": Location & { sessionId: string };
  /** `data` is the file in base64. */
  "atlas.image.add": Location & { name: string; data: string };
  "atlas.board.get": Location;
  "atlas.board.save": Location & { board: AtlasBoardMeta };
  "atlas.card.save": { space: AtlasSpace; board: string; card: AtlasCard };
  "atlas.card.delete": { space: AtlasSpace; board: string; id: string };
  "atlas.proposals.list": Partial<Location>;
  "atlas.proposals.accept": { id: string; text?: string; space?: AtlasSpace };
  "atlas.proposals.reject": { id: string; space?: AtlasSpace };
  "atlas.unfinished": object;
  "atlas.import.kanban": { state: KanbanState };
  "memory.list": object;
  "memory.forget": { id: string };
  "sandboxes.apply": { id: string };
};
export type AtlasCommand = { [K in keyof Input]: { type: K } & Input[K] }[keyof Input];
const ok = z.object({ ok: z.literal(true) });
const revision = z.object({ revision: z.string() });
const memory = z.object({
  id: z.string(),
  topic: z.string(),
  text: z.string(),
  kind: z.string(),
  sources: z
    .array(z.object({ quote: z.string().optional(), role: z.string().optional() }))
    .default([]),
  created: z.string().optional(),
});
export type MemoryRecord = z.infer<typeof memory>;
const responses = {
  "atlas.tree": AtlasTreeSchema,
  "atlas.read": AtlasDocumentSchema,
  "atlas.write": revision,
  "atlas.move": ok,
  "atlas.delete": z.object({ id: z.string() }),
  "atlas.trash.list": z.object({ items: z.array(AtlasTrashItemSchema) }),
  "atlas.trash.restore": z.object({ path: AtlasPathSchema }),
  "atlas.search": z.object({ hits: z.array(AtlasSearchHitSchema) }),
  "atlas.link": ok,
  "atlas.image.add": z.object({ name: z.string() }),
  "atlas.board.get": AtlasBoardSchema,
  "atlas.board.save": revision,
  "atlas.card.save": revision,
  "atlas.card.delete": ok,
  "atlas.proposals.list": z.object({ proposals: z.array(AtlasProposalSchema) }),
  "atlas.proposals.accept": revision,
  "atlas.proposals.reject": ok,
  "atlas.unfinished": z.object({ items: z.array(AtlasUnfinishedSchema) }),
  "atlas.import.kanban": z.object({
    boards: z.array(z.object({ id: z.string(), space: AtlasSpaceSchema, path: AtlasPathSchema })),
  }),
  "memory.list": z.object({ records: z.array(memory) }),
  "memory.forget": ok,
  "sandboxes.apply": ok,
};
/** Commands without a space of their own name the server only when they are for it. */
export const atServer = (space: AtlasSpace) => (space === "server" ? { space } : {});
export async function api<K extends keyof Input>(
  type: K,
  input: Input[K],
): Promise<z.output<(typeof responses)[K]>> {
  const data = await requestAgent({ type, ...input } as AtlasCommand);
  return responses[type].parse(data) as z.output<(typeof responses)[K]>;
}

export function failed(error: unknown, code: "conflict" | "exists" | "not_found") {
  return (
    error instanceof Error && z.object({ code: z.literal(code) }).safeParse(error.cause).success
  );
}
