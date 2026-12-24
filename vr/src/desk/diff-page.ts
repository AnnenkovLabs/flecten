import type { FileChange } from "../client/changes";
import { INK, MONO, SANS, SOFT, STRIPS, TYPE, wrap } from "../surface";
import { t } from "../text";

const SIZE = TYPE.code;
export const LINE = 15;

interface Row {
  text: string;
  mark?: string | undefined;
  heading?: boolean;
}

/** The change as two readable blocks, "Before" and "After"; only the lines that differ are tinted. */
export function diffRows(g: CanvasRenderingContext2D, change: FileChange, width: number): Row[] {
  g.font = `500 ${SIZE}px ${MONO}`;
  const rows: Row[] = [];
  for (const hunk of change.hunks) {
    for (const [title, skip, own, color] of [
      ["Before", "add", "del", STRIPS.removed],
      ["After", "del", "add", STRIPS.added],
    ] as const) {
      const lines = hunk.lines.filter((line) => line.kind !== skip);
      if (!lines.length) continue;
      rows.push({ text: t(title), heading: true });
      for (const line of lines) {
        for (const text of wrap(g, line.text.split("\t").join("  "), width))
          rows.push({ text, mark: line.kind === own ? color : undefined });
      }
    }
  }
  return rows;
}

/** Draws rows with their coloured strips; the caller clips and scrolls. */
export function drawRows(
  g: CanvasRenderingContext2D,
  rows: Row[],
  x: number,
  top: number,
  width: number,
): void {
  rows.forEach((row, index) => {
    const y = top + index * LINE;
    if (row.mark) {
      g.fillStyle = row.mark;
      g.fillRect(x - 4, y, width + 8, LINE);
    }
    g.fillStyle = row.heading ? SOFT : INK;
    g.font = row.heading ? `800 ${TYPE.body}px ${SANS}` : `500 ${SIZE}px ${MONO}`;
    g.fillText(row.text, x, y + 11.5);
  });
}

export const rowsHeight = (rows: Row[]): number => rows.length * LINE;
