import { readFile } from "node:fs/promises";
import { homedir } from "node:os";
import { join, resolve } from "node:path";
import { z } from "zod";
import { type ModelChoice, ModelChoiceSchema } from "../../shared/model-choice";
import { type SkillCard, SkillCardSchema } from "../../shared/skills";
import { atomicWrite } from "../util/atomic";

const MAX_CARDS = 2000;

const StoreSchema = z.object({
  schemaVersion: z.literal(1),
  model: ModelChoiceSchema.optional(),
  /** Keyed by the hash of the skill file, so an edited skill simply has no card yet. */
  cards: z.record(z.string(), SkillCardSchema),
});
type Store = z.infer<typeof StoreSchema>;

export function skillCardsPath(): string {
  const state = process.env.FLECTEN_STATE_DIR?.trim();
  return join(state ? resolve(state) : join(homedir(), ".flecten"), "skill-cards.json");
}

/** Personal skills are shared between projects, and so are their cards. */
export class SkillCardStore {
  #writes: Promise<void> = Promise.resolve();

  constructor(private readonly path: () => string = skillCardsPath) {}

  async read(): Promise<Store> {
    const text = await readFile(this.path(), "utf8").catch((error: NodeJS.ErrnoException) => {
      if (error.code === "ENOENT") return undefined;
      throw error;
    });
    if (text === undefined) return { schemaVersion: 1, cards: {} };
    return StoreSchema.parse(JSON.parse(text) as unknown);
  }

  saveModel(model: ModelChoice): Promise<void> {
    return this.#update((store) => ({ ...store, model }));
  }

  saveCard(revision: string, card: SkillCard): Promise<void> {
    return this.#update((store) => {
      const { [revision]: _previous, ...others } = store.cards;
      const cards = Object.entries(others).slice(1 - MAX_CARDS);
      return { ...store, cards: Object.fromEntries([...cards, [revision, card]]) };
    });
  }

  /** Read again before every write: another window may have saved cards in the meantime. */
  #update(change: (store: Store) => Store): Promise<void> {
    const next = this.#writes.then(async () => {
      const store = change(await this.read());
      await atomicWrite(this.path(), `${JSON.stringify(store, null, 2)}\n`, 0o600);
    });
    this.#writes = next.catch(() => undefined);
    return next;
  }
}
