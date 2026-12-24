import type { LinesLineState } from "../../../../shared/lines";
import type { ThreadItem } from "../types";
import { story } from "./story";

export interface BubbleRow {
  item: ThreadItem;
  side: "me" | "line";
  /** Space above: the first row has none, the same side sits close, a change of side sits apart. */
  gap: "none" | "tight" | "wide";
  /** Time of the first message after a day change or a pause. */
  stamp?: string;
  /** Where a message the line started came from, when it differs from the row before. */
  caption?: string;
}

const PAUSE_MS = 60 * 60 * 1000;

export function bubbleRows(items: ThreadItem[], line: LinesLineState): BubbleRow[] {
  const rows: BubbleRow[] = [];
  let lastAt = "";
  let lastCaption = "";
  for (const item of items) {
    if (item.kind === "approval" || item.kind === "notice") continue;
    const side = item.kind === "message" ? "me" : "line";
    const previous = rows.at(-1);
    const at = "at" in item ? item.at : undefined;
    const card = item.kind === "answer" ? item.lineCard : undefined;
    const entry =
      card?.kind === "say" && card.result.proactive
        ? (line.journal.find((e) => e.toolCallId === card.id) ?? card.result.journal)
        : undefined;
    const caption = entry ? story(entry).title : "";
    rows.push({
      item,
      side,
      gap: !previous ? "none" : previous.side === side ? "tight" : "wide",
      ...(at && timeBreak(lastAt, at) ? { stamp: at } : {}),
      ...(caption && caption !== lastCaption ? { caption } : {}),
    });
    lastCaption = caption;
    if (at) lastAt = at;
  }
  return rows;
}

export function timeBreak(before: string, at: string): boolean {
  if (!before) return true;
  const a = new Date(before);
  const b = new Date(at);
  return a.toDateString() !== b.toDateString() || b.getTime() - a.getTime() >= PAUSE_MS;
}
