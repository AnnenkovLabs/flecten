import { z } from "zod";

/** Started by the harness itself in Persistent, never through the `task` tool. */
export const FRESH_LOOK_AGENT = "fresh-look";

export const OpinionSchema = z
  .object({ verdict: z.enum(["agree", "disagree"]), reason: z.string() })
  .strict()
  .refine(({ verdict, reason }) => verdict === "agree" || reason.trim().length > 0, {
    message: "A disagreement needs its reason.",
    path: ["reason"],
  });
export type Opinion = z.infer<typeof OpinionSchema>;
