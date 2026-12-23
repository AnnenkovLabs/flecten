import { z } from "zod";

/** The two answers to a submitted plan, as the question gate carries them. */
export const PLAN_START = "Start work";
export const PLAN_CHANGE = "Change the plan";

/** `approved` is the file of the plan being carried out, until the next plan begins. */
export type PlanEvent = {
  type: "plan.changed";
  sessionId: string;
  active: boolean;
  approved?: string;
};

export const PlanCommentSchema = z.strictObject({
  /** The selected words, or empty for a comment on a whole section. */
  quote: z.string().max(2_000),
  section: z.string().max(300),
  comment: z.string().trim().min(1).max(4_000),
});
export type PlanComment = z.infer<typeof PlanCommentSchema>;

/** What the review adds to the answer of a plan question. */
export const PlanAnswerSchema = z.strictObject({
  /** Absent: the user asks for changes. */
  start: z.enum(["here", "clean", "chat"]).optional(),
  /** The chat that took the work over, when `start` is `chat`. */
  chatId: z.string().max(128).optional(),
  note: z.string().max(100_000).optional(),
  /** The plan as the user edited it. */
  text: z.string().max(100_000).optional(),
  comments: z.array(PlanCommentSchema).max(100).optional(),
});
export type PlanAnswer = z.infer<typeof PlanAnswerSchema>;

/** A plan as it was shown for review. */
export const PlanDocumentSchema = z.object({
  title: z.string(),
  text: z.string(),
  /** Project-relative file of the plan. */
  path: z.string(),
  /** Lines of `text` that differ from the version the user commented on. */
  changed: z.array(z.number().int().positive()).optional(),
});
export type PlanDocument = z.infer<typeof PlanDocumentSchema>;

/** `data` of a `plan_submit` result. Old results carry only the status. */
export const PlanDataSchema = PlanDocumentSchema.partial().extend({
  kind: z.literal("plan"),
  status: z.enum(["approved", "changes", "dismissed", "moved"]),
  feedback: z.string().optional(),
  comments: z.array(PlanCommentSchema).optional(),
  chatId: z.string().optional(),
});
export type PlanData = z.infer<typeof PlanDataSchema>;
