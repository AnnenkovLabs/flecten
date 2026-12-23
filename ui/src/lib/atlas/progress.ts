import type { AtlasBoard, AtlasEntry } from "../../../../shared/atlas";
import { type AtlasSpace, api } from "./api";

/** A damaged board is left out: it reports its own error when opened, the overview stays. */
export async function loadBoards(space: AtlasSpace, entries: AtlasEntry[]) {
  const boards = entries.filter((e) => e.kind === "board");
  const loaded = await Promise.allSettled(
    boards.map(({ path }) => api("atlas.board.get", { space, path })),
  );
  return loaded.flatMap((result) => (result.status === "fulfilled" ? [result.value] : []));
}

/** The cards of a milestone across boards, and how many sit in a done column. */
export function progress(boards: AtlasBoard[], milestone: string) {
  let total = 0;
  let done = 0;
  for (const board of boards) {
    for (const card of board.cards) {
      if (card.milestone !== milestone) continue;
      total++;
      if (board.columns.find((c) => c.id === card.status)?.role === "done") done++;
    }
  }
  return { total, done };
}
