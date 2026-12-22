import { z } from "zod";
import {
  type FlamewakeAsk,
  FlamewakeAskSchema,
  FlamewakeStatusSchema,
  FlamewakeTellSchema,
} from "../../../../shared/flamewake";
import { requestAgent } from "../desktop";

export type FlamewakeCommand =
  | { type: "flamewake.state" }
  | { type: "flamewake.enable"; on: boolean }
  | { type: "flamewake.ask"; ask: FlamewakeAsk };

export const changed = FlamewakeStatusSchema.extend({ type: z.literal("flamewake.changed") });
export const told = z.object({ type: z.literal("flamewake.tell"), tell: FlamewakeTellSchema });
export type FlamewakeEvent = z.infer<typeof changed> | z.infer<typeof told>;

/** What the page sends: an ask of the engine, an ask only Flecten answers, or a key that Flecten keeps for itself. */
const pageAsk = z.union([
  FlamewakeAskSchema,
  z.object({ type: z.literal("enable"), on: z.boolean() }),
  z.object({ type: z.literal("open"), what: z.enum(["key_page", "notes"]) }),
  z.object({ type: z.literal("leave") }),
]);
export const pageMessage = z.discriminatedUnion("type", [
  z.object({ type: z.literal("ask"), ask: pageAsk }),
  z.object({
    type: z.literal("key"),
    key: z.string(),
    ctrlKey: z.boolean(),
    metaKey: z.boolean(),
    shiftKey: z.boolean(),
    altKey: z.boolean(),
  }),
]);

const snapshot = FlamewakeStatusSchema.extend({ history: FlamewakeTellSchema.array() });
const ack = z.object({});

export async function state(on?: boolean) {
  return snapshot.parse(
    await requestAgent(
      on === undefined ? { type: "flamewake.state" } : { type: "flamewake.enable", on },
    ),
  );
}

export async function ask(input: FlamewakeAsk) {
  const ask = FlamewakeAskSchema.parse(input);
  ack.parse(await requestAgent({ type: "flamewake.ask", ask }));
}
