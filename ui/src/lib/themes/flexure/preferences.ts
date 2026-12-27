import { z } from "zod";
import { SIDEBAR_WIDTH } from "./string";

const KEY = "flecten.flexure";
const schema = z.object({
  width: z.number().min(SIDEBAR_WIDTH.min).max(SIDEBAR_WIDTH.max).default(SIDEBAR_WIDTH.default),
  recent: z
    .array(z.enum(["ide", "atlas", "kanban", "review", "twin", "lines", "flamewake"]))
    .default(["atlas", "kanban", "review"]),
  workFolded: z.boolean().default(false),
  settledOpen: z.boolean().default(false),
  /** Chats put into Settled or taken out of it by hand, by the key of the chat. */
  marks: z.record(z.string(), z.object({ settled: z.boolean(), at: z.string() })).default({}),
  /** The level each model was last used with, by `provider/model`. */
  levels: z.record(z.string(), z.string()).default({}),
});
export type FlexurePreferences = z.infer<typeof schema>;

export function readFlexure(): FlexurePreferences {
  try {
    const saved = schema.safeParse(JSON.parse(localStorage.getItem(KEY) ?? "{}"));
    if (saved.success) return saved.data;
  } catch {
    // The theme works with its defaults when the profile store is blocked.
  }
  return schema.parse({});
}

export function saveFlexure(change: Partial<FlexurePreferences>): void {
  try {
    localStorage.setItem(KEY, JSON.stringify({ ...readFlexure(), ...change }));
  } catch {
    // Keep the change for this window.
  }
}
