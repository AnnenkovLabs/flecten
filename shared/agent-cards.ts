import { z } from "zod";
import { MarketplaceCategorySchema } from "./module-marketplace";
import { ModuleIdSchema } from "./modules";
import { ReviewSeveritySchema } from "./review";

/** The cards an agent can put into its answer: `data` of the card tools. */
export const ModuleCardItemSchema = z.object({
  name: ModuleIdSchema,
  title: z.string().min(1).max(100),
  publisher: z.string().max(100),
  description: z.string(),
  category: MarketplaceCategorySchema.optional(),
  /** Catalog it was found in. Absent: installed from a folder. */
  source: z.string().optional(),
});
export type ModuleCardItem = z.infer<typeof ModuleCardItemSchema>;

export const FileCardItemSchema = z.object({
  /** Canonical absolute path. */
  path: z.string().min(1),
  /** Path as shown: relative to the working folder when inside it. */
  shown: z.string().min(1),
  name: z.string().min(1),
  bytes: z.number().int().nonnegative(),
  /** Set for pictures, which get a thumbnail. */
  mediaType: z.string().optional(),
  /** Outside the working folder: the built-in viewer cannot open it. */
  outside: z.boolean(),
});
export type FileCardItem = z.infer<typeof FileCardItemSchema>;

export const CardFindingSchema = z
  .object({
    file: z.string().min(1).max(1000).describe("Path relative to the project"),
    line: z.number().int().min(1),
    severity: ReviewSeveritySchema,
    summary: z.string().trim().min(1).max(200).describe("The defect in one sentence"),
    failure: z
      .string()
      .trim()
      .min(1)
      .max(1500)
      .describe("What goes wrong: the input or state and the wrong result it leads to"),
  })
  .strict();
export type CardFinding = z.infer<typeof CardFindingSchema>;

export const AgentCardSchema = z.discriminatedUnion("kind", [
  z.object({
    kind: z.literal("module_cards"),
    reason: z.string().max(300).optional(),
    modules: z.array(ModuleCardItemSchema).min(1).max(4),
  }),
  z.object({
    kind: z.literal("file_cards"),
    caption: z.string().max(300).optional(),
    files: z.array(FileCardItemSchema).min(1).max(10),
  }),
  z.object({
    kind: z.literal("chat_card"),
    /** Id the chat gets when started, so its existence says whether it was. */
    chatId: z.string().startsWith("s_").max(128),
    title: z.string().min(1).max(72),
    brief: z.string().min(1),
    reason: z.string().max(300).optional(),
  }),
  z.object({
    kind: z.literal("findings_card"),
    findings: z.array(CardFindingSchema).min(1).max(30),
  }),
  z.object({
    kind: z.literal("chapter_card"),
    title: z.string().min(1).max(60),
    summary: z.string().max(160).optional(),
  }),
]);
export type AgentCard = z.infer<typeof AgentCardSchema>;

/** Only these tools draw cards: data of the same shape from another tool draws nothing. */
const CARD_TOOLS: Record<string, AgentCard["kind"]> = {
  module_suggest: "module_cards",
  module_install_folder: "module_cards",
  send_file: "file_cards",
  suggest_new_chat: "chat_card",
  report_findings: "findings_card",
  mark_chapter: "chapter_card",
};

export function readCard(tool: string | undefined, data: unknown): AgentCard | undefined {
  const kind = tool === undefined ? undefined : CARD_TOOLS[tool];
  if (!kind) return undefined;
  const parsed = AgentCardSchema.safeParse(data);
  return parsed.success && parsed.data.kind === kind ? parsed.data : undefined;
}
