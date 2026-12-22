/** A mounted row, or the space of the unmounted rows before the next one. */
export type RowEntry = { key: string; index: number } | { key: string; height: number };

/**
 * The visible window plus the rows that hold the two ends of the selection, in order.
 * The browser keeps a selection only while both end rows stay in the document.
 */
export function rowEntries(
  ids: readonly string[],
  window: { start: number; end: number },
  pinned: readonly number[],
  offset: (index: number) => number,
): RowEntry[] {
  const mounted = pinned.filter(
    (index) => index >= 0 && index < ids.length && (index < window.start || index >= window.end),
  );
  for (let index = window.start; index < Math.min(window.end, ids.length); index += 1)
    mounted.push(index);
  mounted.sort((a, b) => a - b);
  const entries: RowEntry[] = [];
  let next = 0;
  const gap = (to: number, key: string) => {
    if (to > next) entries.push({ key: `gap:${key}`, height: offset(to) - offset(next) });
  };
  for (const index of mounted) {
    if (index < next) continue;
    const key = ids[index] ?? String(index);
    gap(index, key);
    entries.push({ key, index });
    next = index + 1;
  }
  gap(ids.length, "");
  return entries;
}
