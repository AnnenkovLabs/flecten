import { REASONING_EFFORTS } from "../../../../../shared/reasoning-effort";
import { type LevelSet, levelsOf } from "../../models/choice";
import type { PickerGroup } from "../../models/picker-list";
import type { ReasoningChoice } from "../../types";

/** The name lives left of this share of the row, the levels to its right. */
export const SCALE_FROM = 0.52;
const HOLD = 0.12;
/** Up to here the word of the level stands behind the end of the sheet, later inside it. */
export const WORD_INSIDE = 0.76;

export interface ScaleStop {
  level: ReasoningChoice;
  /** Where the stop stands, as a share of the row. */
  at: number;
}

/** What a model can be set to, from the least thinking to the most. */
function choices(set: LevelSet): ReasoningChoice[] {
  if (set.toggle) return ["none", "auto"];
  return set.auto ? ["auto", ...set.levels] : set.levels;
}

/** Stops of every model on one shared scale, so equal levels stand under each other. */
export function scaleStops(groups: readonly PickerGroup[]): Map<string, ScaleStop[]> {
  const sets = groups.flatMap(({ provider, entries }) =>
    entries.map((entry) => ({
      key: modelKey(provider.id, entry),
      set: levelsOf(provider.models, entry.id),
    })),
  );
  const used = new Set(sets.flatMap(({ set }) => (set.toggle ? [] : choices(set))));
  const columns = (["auto", ...REASONING_EFFORTS] as ReasoningChoice[]).filter((level) =>
    used.has(level),
  );
  const last = Math.max(1, columns.length - 1);
  const at = (column: number): number => SCALE_FROM + ((1 - SCALE_FROM) * column) / last;
  return new Map(
    sets.map(({ key, set }) => [
      key,
      choices(set).map((level, index) => ({
        level,
        // A model that can only think or not goes from one end to the other.
        at: at(set.toggle ? index * last : columns.indexOf(level)),
      })),
    ]),
  );
}

export function modelKey(
  provider: string,
  entry: { id: string; family: string | undefined },
): string {
  return `${provider}/${entry.family ?? entry.id}`;
}

/** The stop under the pointer, or nothing while it is over the name. */
export function stopAt(stops: readonly ScaleStop[], share: number): ScaleStop | undefined {
  if (share < SCALE_FROM - HOLD) return undefined;
  return stops.find((stop) => share <= stop.at) ?? stops.at(-1);
}
