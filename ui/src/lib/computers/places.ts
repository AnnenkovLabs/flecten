import { t } from "../i18n.svelte";
import type { Place } from "../place";
import { type Candidate, chooseComputer } from "./choice";
import { computers } from "./store.svelte";

/** A folder where the chat of the start screen could work instead. */
export interface Spot extends Place {
  path: string;
  /** Name of the computer, or "This computer". */
  label: string;
  folder: string;
  current: boolean;
}

export function chatSpots(
  here: { path: string; name: string; location?: string | undefined },
  repository: string | null,
): Spot[] {
  const away = computers.find(here.location);
  if (here.location && !away) return [];
  const others = computers
    .elsewhere(repository, here.location)
    .filter(({ computer }) => computer.status === "online");
  const local =
    away && repository
      ? computers.local().find((entry) => !entry.location && entry.repository === repository)
      : undefined;
  if (!local && !others.length) return [];
  const spot = (
    label: string,
    folder: { path: string; name: string },
    location?: string,
    current = false,
  ): Spot => ({ label, path: folder.path, folder: folder.name, location, current });
  return [
    ...(local ? [spot(t("This computer"), local)] : []),
    spot(away?.name ?? t("This computer"), here, here.location, true),
    ...others.map(({ computer, project }) => spot(computer.name, project, computer.id)),
  ];
}

/**
 * The spot a new chat would start on if Flecten chooses, or nothing when there is nothing to
 * choose between. `model` is `provider/model`.
 */
export function automaticSpot(
  spots: readonly Spot[],
  model: string,
): { spot: Spot; free: number } | undefined {
  const candidates = spots.map((spot): Candidate & { spot: Spot } => {
    const computer = computers.find(spot.location);
    return {
      spot,
      location: spot.location,
      online: !spot.location || computer?.status === "online",
      folder: true,
      // This computer always counts for its own models.
      model: !spot.location || Boolean(computer?.models?.includes(model)),
      load: spot.location ? (computer?.load ?? null) : computers.load,
      weight: spot.location ? (computers.choice.weights[spot.location] ?? 1) : 1,
    };
  });
  const current = candidates.find((candidate) => candidate.spot.current);
  if (!current || candidates.filter((candidate) => candidate.load).length < 2) return;
  const { spot, load } = chooseComputer(candidates, current);
  return { spot, free: load ? Math.max(0, Math.round(load.cores * (1 - load.cpu))) : 0 };
}
