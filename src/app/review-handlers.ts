import {
  ReviewRunRefInputSchema,
  ReviewStartInputSchema,
  ReviewSuggestInputSchema,
  ReviewTriageInputSchema,
} from "../../shared/review";
import type { Handler } from "./server-session-handlers";
import type { AppService } from "./service-types";

export const REVIEW_COMMANDS = [
  "review.overview",
  "review.suggest",
  "review.start",
  "review.get",
  "review.stop",
  "review.list",
  "review.triage",
  "review.delete",
] as const;
export type ReviewCommandType = (typeof REVIEW_COMMANDS)[number];

export function reviewHandlers(app: AppService): Record<ReviewCommandType, Handler> {
  return {
    "review.overview": async () => ({ review: await app.review.overview() }),
    "review.suggest": async (command) => ({
      review: await app.review.suggest(ReviewSuggestInputSchema.parse(command)),
    }),
    "review.start": async (command) => ({
      review: await app.review.start(ReviewStartInputSchema.parse(command)),
    }),
    "review.get": async (command) => ({
      review: await app.review.get(ReviewRunRefInputSchema.parse(command).id),
    }),
    "review.stop": async (command) => ({
      review: await app.review.stop(ReviewRunRefInputSchema.parse(command).id),
    }),
    "review.list": async () => ({ review: await app.review.list() }),
    "review.triage": async (command) => ({
      review: await app.review.triage(ReviewTriageInputSchema.parse(command)),
    }),
    "review.delete": async (command) => ({
      review: await app.review.delete(ReviewRunRefInputSchema.parse(command).id),
    }),
  };
}
