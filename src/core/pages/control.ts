import { z } from "zod";
import { PageReadSchema, PageSearchSchema } from "./archive";

export const ActivePageSchema = z
  .object({
    title: z.string().trim().min(1).max(200),
    objective: z.string().trim().min(1).max(2000),
  })
  .strict();

const begin = ActivePageSchema.extend({ op: z.literal("begin") });
export const PageReportSchema = z
  .object({
    summary: z.string().trim().min(1).max(8000),
    evidence: z.array(z.string().trim().min(1).max(2000)).min(1).max(20),
    next: z.string().trim().min(1).max(4000),
    findings: z.array(z.string().trim().min(1).max(12000)).max(30).optional(),
    openRisks: z.array(z.string().trim().min(1).max(2000)).max(20).optional(),
    result: z.string().trim().min(1).max(100000).optional(),
  })
  .strict();
const compactBase = z
  .object({
    op: z.literal("compact"),
    focus: z.string().trim().min(1).max(2000).optional(),
    title: z.string().trim().min(1).max(200).optional(),
    summary: PageReportSchema.shape.summary.optional(),
    evidence: PageReportSchema.shape.evidence.optional(),
    next: PageReportSchema.shape.next.optional(),
    findings: PageReportSchema.shape.findings,
    openRisks: PageReportSchema.shape.openRisks,
    result: PageReportSchema.shape.result,
    finalResult: z.string().trim().min(1).max(100000).optional(),
  })
  .strict();

const compact = compactBase.refine(
  (value) => {
    const hasAny =
      value.summary !== undefined || value.evidence !== undefined || value.next !== undefined;
    const hasAll =
      value.summary !== undefined && value.evidence !== undefined && value.next !== undefined;
    return !hasAny || hasAll;
  },
  {
    message:
      "Supply either no report fields (to summarize in-context) or all of summary, evidence, and next.",
  },
);
const complete = PageReportSchema.extend({
  op: z.literal("complete"),
  title: z.string().trim().min(1).max(200).optional(),
  finalResult: z.string().trim().min(1).max(100000).optional(),
});
const block = PageReportSchema.extend({ op: z.literal("block") });
const rewind = z
  .object({
    op: z.literal("rewind"),
    summary: PageReportSchema.shape.summary,
    next: PageReportSchema.shape.next,
    focus: z.string().trim().min(1).max(2000).optional(),
  })
  .strict();

export const PageCommandSchema = z.discriminatedUnion("op", [
  begin,
  compact,
  complete,
  block,
  rewind,
  z.object({ op: z.literal("list") }).strict(),
  PageReadSchema.extend({ op: z.literal("read") }),
  PageSearchSchema.extend({ op: z.literal("search") }),
]);

export const PageInputSchema = z.preprocess((value) => {
  if (value && typeof value === "object" && !Array.isArray(value)) {
    const cleaned: Record<string, unknown> = {};
    for (const [key, entry] of Object.entries(value as Record<string, unknown>)) {
      if (entry !== null && entry !== undefined) cleaned[key] = entry;
    }
    if (!("op" in cleaned)) {
      const keys = Object.keys(cleaned);
      if (
        typeof cleaned.summary === "string" ||
        keys.every((key) => key === "focus" || key === "title")
      ) {
        cleaned.op = "compact";
      }
    }
    return cleaned;
  }
  return value;
}, PageCommandSchema);

export function parsePageCommand(value: unknown) {
  return PageInputSchema.safeParse(value);
}

// Provider schemas require an object root; the runtime validates each operation separately.
export const PageToolSchema = z
  .object({
    op: z
      .enum(["compact", "complete", "begin", "block", "rewind", "list", "read", "search"])
      .optional(),
    ...ActivePageSchema.partial().shape,
    ...compactBase.omit({ op: true }).partial().shape,
    ...PageReadSchema.partial().shape,
    query: PageSearchSchema.shape.query.optional(),
  })
  .strict();

export type ActivePage = z.infer<typeof ActivePageSchema>;
export type PageReport = z.infer<typeof PageReportSchema>;
export type PageCommand = z.infer<typeof PageCommandSchema>;

export type InlinePageReportCommand =
  | (Extract<PageCommand, { op: "compact" }> & PageReport)
  | Extract<PageCommand, { op: "complete" | "block" }>;

export function hasInlinePageReport(command: PageCommand): command is InlinePageReportCommand {
  if (command.op === "complete" || command.op === "block") return true;
  if (command.op !== "compact") return false;
  return (
    command.summary !== undefined && command.evidence !== undefined && command.next !== undefined
  );
}
