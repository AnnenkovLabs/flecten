/**
 * Composes the things of one step so that nothing overlaps: the sentence on top, the things under it
 * in rows on one arc around the head. When it is too much for the table, all of it shrinks. Pure.
 */

export interface Item {
  id: number;
  sentence: boolean;
  w: number;
  h: number;
}
export interface Slot {
  x: number;
  y: number;
  z: number;
  scale: number;
}

const GAP = 0.022;
const ROW_WIDTH = 0.74;
const HEIGHT = 0.53;
/** Along the arc: under 30 degrees to each side of the seat. */
const WIDTH = 0.9;
/** Where the middle of the arc stands, a little behind the table's centre. */
const DEPTH = -0.1;
/** The closing sentence is the largest. */
export const CONCLUSION = 1.18;

interface Row {
  items: { item: Item; scale: number }[];
  w: number;
  h: number;
}

function compose(items: Item[], boost: number): { rows: Row[]; w: number; h: number } {
  const rows: Row[] = [];
  let open: Row | undefined;
  for (const item of [...items].sort((a, b) => Number(b.sentence) - Number(a.sentence))) {
    const scale = item.sentence ? boost : 1;
    const [w, h] = [item.w * scale, item.h * scale];
    if (open && open.w + GAP + w <= ROW_WIDTH) {
      open.items.push({ item, scale });
      open.w += GAP + w;
      open.h = Math.max(open.h, h);
      continue;
    }
    const row = { items: [{ item, scale }], w, h };
    rows.push(row);
    // A sentence has a row to itself.
    open = item.sentence ? undefined : row;
  }
  return {
    rows,
    w: Math.max(...rows.map((r) => r.w)),
    h: rows.reduce((sum, r) => sum + r.h, GAP * (rows.length - 1)),
  };
}

export function arrange(
  items: Item[],
  conclusion: boolean,
  eye: { x: number; z: number },
): Map<number, Slot> {
  const slots = new Map<number, Slot>();
  if (!items.length) return slots;
  const plan = compose(items, conclusion ? CONCLUSION : 1);
  const scale = Math.min(1, WIDTH / plan.w, HEIGHT / plan.h);
  // One lower edge at a comfortable reading height, never into the table.
  const floor = Math.min(0.23, Math.max(0.065, 0.29 - (plan.h * scale) / 2));
  const radius = eye.z - DEPTH;

  let y = floor + plan.h * scale;
  for (const row of plan.rows) {
    let x = (-row.w * scale) / 2;
    for (const { item, scale: own } of row.items) {
      const w = item.w * own * scale;
      const angle = (x + w / 2) / radius;
      // Things of one row stand on the same edge.
      slots.set(item.id, {
        x: eye.x + radius * Math.sin(angle),
        y: y - row.h * scale + (item.h * own * scale) / 2,
        z: eye.z - radius * Math.cos(angle),
        scale: own * scale,
      });
      x += w + GAP * scale;
    }
    y -= (row.h + GAP) * scale;
  }
  return slots;
}
