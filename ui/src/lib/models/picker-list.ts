import type { ModelRef } from "../model-picker-preferences";
import type { ProviderInfo } from "../types";
import { entryOf, listModels, type ModelEntry, modelLabel } from "./choice";

export interface PickerGroup {
  provider: ProviderInfo;
  entries: ModelEntry[];
  expanded: boolean;
}

export interface Favorite {
  ref: ModelRef;
  entry: ModelEntry;
  providerName: string;
  name: string;
  /** The level written into a favourite saved by its full id. */
  level: ReturnType<typeof modelLabel>["level"];
}

/** Providers with the models a query leaves; searching opens every group. */
export function pickerGroups(
  providers: ProviderInfo[],
  query: string,
  collapsed: readonly string[],
): PickerGroup[] {
  const needle = query.trim().toLowerCase();
  return providers
    .map((provider) => ({
      provider,
      entries: listModels(provider.models).filter(
        (entry) =>
          !needle ||
          entry.name.toLowerCase().includes(needle) ||
          provider.name.toLowerCase().includes(needle) ||
          entry.ids.some((id) => id.toLowerCase().includes(needle)),
      ),
      expanded: Boolean(needle) || !collapsed.includes(provider.id),
    }))
    .filter((group) => group.entries.length > 0);
}

export function isSaved(ref: ModelRef, provider: string, entry: ModelEntry): boolean {
  return ref.provider === provider && (ref.model === entry.family || entry.ids.includes(ref.model));
}

export function favoriteChips(providers: ProviderInfo[], favorites: ModelRef[]): Favorite[] {
  return favorites.flatMap((ref) => {
    const provider = providers.find((candidate) => candidate.id === ref.provider);
    const entry = provider && entryOf(provider.models, ref.model);
    if (!provider || !entry || entry.info.disabled || provider.models[ref.model]?.disabled)
      return [];
    const { name, level } = modelLabel(provider.models, ref.model);
    return [{ ref, entry, providerName: provider.name, name: level ? name : entry.name, level }];
  });
}
