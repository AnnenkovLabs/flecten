import { z } from "zod";
import type { ComputerLoad } from "../../../../shared/computers";

// Which computer a new chat should start on, when the person lets Flecten choose.

export const WEIGHTS = [2, 1, 0] as const;
export type Weight = (typeof WEIGHTS)[number];

export interface Candidate {
  /** Absent for this computer. */
  location?: string | undefined;
  online: boolean;
  /** It has a folder of the same repository. */
  folder: boolean;
  /** The picked model is connected there. */
  model: boolean;
  load: ComputerLoad | null;
  weight: Weight;
}

/** Another computer has to be this much better than the current one to take the chat. */
const LEAD = 1.2;

/** Free computing power as the person weighs it. */
export function score(load: ComputerLoad, weight: Weight): number {
  return ((load.cores * (1 - load.cpu) * load.memory) / (1 + load.running)) * weight;
}

function points(candidate: Candidate): number {
  const { online, folder, model, load, weight } = candidate;
  if (!online || !folder || !model || !load || load.cpu >= 0.95 || load.memory <= 0.05) return 0;
  return score(load, weight);
}

export function chooseComputer<T extends Candidate>(candidates: readonly T[], current: T): T {
  let best = current;
  let top = 0;
  for (const candidate of candidates) {
    const value = points(candidate);
    if (value > top) [best, top] = [candidate, value];
  }
  // A computer that told nothing about itself cannot be shown to be worse than another.
  if (top === 0 || !current.load) return current;
  const own = points(current);
  return own > 0 && top <= own * LEAD ? current : best;
}

const KEY = "flecten.computers.choice";
const Saved = z.object({
  on: z.boolean(),
  weights: z.record(z.string(), z.union([z.literal(0), z.literal(1), z.literal(2)])),
});
export type Choice = z.infer<typeof Saved>;

export function readChoice(): Choice {
  try {
    const saved = Saved.safeParse(JSON.parse(localStorage.getItem(KEY) ?? "null"));
    if (saved.success) return saved.data;
  } catch {
    // Without stored settings the person chooses by hand.
  }
  return { on: false, weights: {} };
}

export function saveChoice(choice: Choice): void {
  try {
    localStorage.setItem(KEY, JSON.stringify(choice));
  } catch {
    // Keep the choice for this window.
  }
}
