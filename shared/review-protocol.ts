import type { z } from "zod";
import type {
  ReviewRunRefInputSchema,
  ReviewStartInputSchema,
  ReviewSuggestInputSchema,
  ReviewTriageInputSchema,
} from "./review";

type RunRef = z.input<typeof ReviewRunRefInputSchema>;

export type ReviewCommand = { requestId: string } & (
  | { type: "review.overview" }
  | ({ type: "review.suggest" } & z.input<typeof ReviewSuggestInputSchema>)
  | ({ type: "review.start" } & z.input<typeof ReviewStartInputSchema>)
  | ({ type: "review.get" } & RunRef)
  | ({ type: "review.stop" } & RunRef)
  | { type: "review.list" }
  | ({ type: "review.triage" } & z.input<typeof ReviewTriageInputSchema>)
  | ({ type: "review.delete" } & RunRef)
  | { type: "review.forget"; file: string; title: string }
  | { type: "review.unsuggest" }
);
