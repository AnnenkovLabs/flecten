import type { TwinArea, TwinCandidate } from "../../../../shared/twin";
import { t } from "../i18n.svelte";

export function twinReactionLabel(reaction: TwinCandidate["reaction"]): string {
  switch (reaction) {
    case "anger":
      return t("Anger");
    case "calm":
      return t("Calm edit");
    case "like":
      return t("Like");
    case "delight":
      return t("Delight");
  }
}

/** How much an entry may decide: one event, a repeat, the user's own rule, or an old summary. */
export function twinLayerLabel(trait: Pick<TwinCandidate, "layer" | "basis">): string {
  switch (trait.layer) {
    case "case":
      return t("Single case");
    case "pattern":
      return t("Repeated in {0} cases", [trait.basis.length + 1]);
    case "rule":
      return t("Your rule");
    case "hint":
      return t("Old summary");
  }
}

/** Area names are the user's own words and are never translated. */
export function twinAreaLabel(area: TwinArea | undefined): string {
  if (!area) return t("Everywhere");
  return area.subtype ? `${area.type} / ${area.subtype}` : area.type;
}

/** Types in the library, for the filter above the list. */
export function twinTypes(entries: readonly Pick<TwinCandidate, "area">[]): string[] {
  return [...new Set(entries.flatMap(({ area }) => (area ? [area.type] : [])))].sort((a, b) =>
    a.localeCompare(b),
  );
}
