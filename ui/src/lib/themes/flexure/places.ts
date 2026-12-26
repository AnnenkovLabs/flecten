import type { IconName } from "../../types";
import type { Palette } from "./light";

export type PlaceId =
  "agent" | "ide" | "atlas" | "kanban" | "review" | "twin" | "lines" | "flamewake";

/** The light of every place. The agent's own follows the accent of the theme. */
export const PLACE_LIGHT: Record<PlaceId, Palette> = {
  agent: ["#120b33", "#7a55d8", "#ffc7b0", "#b7a1e8"],
  ide: ["#0a1230", "#4a6be0", "#d9e4ff", "#93aef5"],
  atlas: ["#04201a", "#21a06b", "#e6ffc4", "#5fcf8e"],
  kanban: ["#1d0b2c", "#a04fc4", "#ffd0e4", "#cf9ae6"],
  review: ["#0c1a2c", "#3f86b8", "#fff0c9", "#86bce0"],
  twin: ["#15151b", "#7c7c8c", "#ffffff", "#c9c9d6"],
  lines: ["#04182c", "#1f8fc4", "#d2fbff", "#5ec4e6"],
  flamewake: ["#2b0b04", "#e2561a", "#ffe19a", "#ff7a2f"],
};

export const PLACE_ICON: Record<PlaceId, IconName> = {
  agent: "chat",
  ide: "terminal",
  atlas: "book",
  kanban: "kanban",
  review: "review",
  twin: "eye",
  lines: "lines",
  flamewake: "flamewake",
};

const RECENT = 3;

/** The places opened last, newest first; the chats are always there and are not listed. */
export function visitPlace(recent: readonly PlaceId[], place: PlaceId): PlaceId[] {
  if (place === "agent" || recent.includes(place)) return [...recent];
  return [place, ...recent].slice(0, RECENT);
}
