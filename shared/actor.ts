import { z } from "zod";

/** Who wrote a message: the person, their Twin, or the agent of another chat. */
export const ActorSchema = z.enum(["user", "twin", "agent"]);
export type Actor = z.infer<typeof ActorSchema>;

/** Only the person's own words carry their authority, memory and prompt history. */
export const isHuman = (actor?: unknown): boolean => actor !== "twin" && actor !== "agent";
