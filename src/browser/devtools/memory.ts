import { join } from "node:path";
import type { CDPSession, Page } from "playwright-core";
import { bytes, plural } from "./format";
import { type ClassTotals, HeapGraph } from "./heap-graph";
import { HeapParser } from "./heap-parse";

const KEPT = 4;
/** The engine's own bookkeeping, which grows with any code that runs and says nothing of a leak. */
const INTERNAL = [
  "(compiled code)",
  "(object shape)",
  "(system)",
  "system",
  "(GC roots)",
  "(Global handles)",
  "C++ Persistent roots",
  "UtilityScript",
  "InjectedScript",
];

const internal = (name: string) =>
  name.startsWith("blink::") ||
  INTERNAL.some((prefix) => name === prefix || name.startsWith(`${prefix} `));

interface Snapshot {
  number: number;
  graph: HeapGraph;
  size: number;
  classes: ClassTotals[];
}

const byPage = new WeakMap<Page, { next: number; taken: Snapshot[] }>();

function stateOf(page: Page) {
  let state = byPage.get(page);
  if (!state) {
    state = { next: 1, taken: [] };
    byPage.set(page, state);
  }
  return state;
}

function snapshotOf(page: Page, number?: number): Snapshot {
  const { taken } = stateOf(page);
  const found = number === undefined ? taken.at(-1) : taken.find((item) => item.number === number);
  if (!found)
    throw new Error(
      taken.length
        ? `No snapshot ${number}. Kept: ${taken.map((item) => item.number).join(", ")}.`
        : 'No snapshot yet. Call browser_memory with operation "snapshot".',
    );
  return found;
}

const detachedText = (classes: ClassTotals[]) => {
  const held = classes.filter((item) => item.detached).sort((a, b) => b.detached - a.detached);
  const total = held.reduce((sum, item) => sum + item.detached, 0);
  return total
    ? `${plural(total, "detached DOM node")} still held: ${held
        .slice(0, 5)
        .map((item) => `${item.detached} ${item.name}`)
        .join(", ")}`
    : "no detached DOM nodes";
};

/** Ids of the largest detached nodes, the usual start of a leak hunt. */
function detachedIds({ graph }: Snapshot): string {
  const sizes = graph.retained();
  const found: number[] = [];
  for (let node = 0; node < graph.count; node += 1) if (graph.detached(node)) found.push(node);
  return found
    .sort((a, b) => (sizes[b] ?? 0) - (sizes[a] ?? 0))
    .slice(0, 8)
    .map(
      (node) => `@${graph.id(node)} ${graph.name(node).slice(0, 50)} (${bytes(sizes[node] ?? 0)})`,
    )
    .join(", ");
}

/** Takes a snapshot after a garbage collection and keeps the last few for comparison. */
export async function takeSnapshot(page: Page, cdp: CDPSession, dir: string): Promise<string> {
  const state = stateOf(page);
  const path = join(dir, `heap-${Date.now()}.heapsnapshot`);
  const file = Bun.file(path).writer();
  const parser = new HeapParser();
  let failure: unknown;
  const take = ({ chunk }: { chunk: string }) => {
    file.write(chunk);
    try {
      parser.write(chunk);
    } catch (error) {
      failure = error;
    }
  };
  cdp.on("HeapProfiler.addHeapSnapshotChunk", take);
  try {
    await cdp.send("HeapProfiler.enable");
    await cdp.send("HeapProfiler.collectGarbage");
    await cdp.send("HeapProfiler.takeHeapSnapshot", { reportProgress: false });
  } finally {
    cdp.off("HeapProfiler.addHeapSnapshotChunk", take);
    await file.end();
  }
  if (failure) throw failure;
  const graph = new HeapGraph(parser.end());
  let size = 0;
  for (let node = 0; node < graph.count; node += 1) size += graph.selfSize(node);
  const previous = state.taken.at(-1);
  const taken = { number: state.next++, graph, size, classes: graph.classes() };
  state.taken.push(taken);
  if (state.taken.length > KEPT) state.taken.shift();
  const grown = previous ? size - previous.size : 0;
  return [
    `Snapshot ${taken.number}: ${bytes(size)} in ${graph.count} objects, ${detachedText(taken.classes)}.`,
    ...(previous
      ? [
          `${grown >= 0 ? "Grew" : "Shrank"} by ${bytes(Math.abs(grown))} since snapshot ${previous.number}. Call browser_memory with operation "compare".`,
        ]
      : ["Do the suspected action on the page, take another snapshot and compare them."]),
    `File: ${path}`,
  ].join("\n");
}

export function summarizeHeap(page: Page, number?: number, find?: string): string {
  const snapshot = snapshotOf(page, number);
  const needle = find?.toLowerCase();
  const classes = snapshot.classes
    .filter((item) => (needle ? item.name.toLowerCase().includes(needle) : !internal(item.name)))
    .sort((a, b) => b.retained - a.retained);
  const ids = detachedIds(snapshot);
  return [
    `Snapshot ${snapshot.number}: ${bytes(snapshot.size)}, ${detachedText(snapshot.classes)}.`,
    ...(ids ? [`Largest detached: ${ids}`] : []),
    "Constructor: count, own size, retained size",
    ...classes
      .slice(0, 15)
      .map(
        (item) =>
          `${item.name.slice(0, 60)}: ${item.count}, ${bytes(item.self)}, ${bytes(item.retained)}${item.detached ? `, ${item.detached} detached` : ""}`,
      ),
    ...(classes.length > 15 ? [`${classes.length - 15} more; narrow with find.`] : []),
    'Call browser_memory with operation "retainers" and id or class to see what keeps one alive.',
  ].join("\n");
}

export function compareHeap(page: Page, base?: number, number?: number): string {
  const { taken } = stateOf(page);
  const after = snapshotOf(page, number);
  const before = base === undefined ? taken[taken.indexOf(after) - 1] : snapshotOf(page, base);
  if (!before) throw new Error("Two snapshots are needed. Take another one after the action.");
  const known = new Set<number>();
  for (let node = 0; node < before.graph.count; node += 1) known.add(before.graph.id(node));
  const { graph } = after;
  const sizes = graph.retained();
  const fresh = new Map<string, { count: number; detached: number; largest: number }>();
  for (let node = 0; node < graph.count; node += 1) {
    if (known.has(graph.id(node))) continue;
    const name = graph.className(node);
    const entry = fresh.get(name) ?? { count: 0, detached: 0, largest: node };
    entry.count += 1;
    if (graph.detached(node)) entry.detached += 1;
    if (
      (sizes[node] ?? 0) > (sizes[entry.largest] ?? 0) ||
      (graph.detached(node) && !graph.detached(entry.largest))
    )
      entry.largest = node;
    fresh.set(name, entry);
  }
  const old = new Map(before.classes.map((item) => [item.name, item]));
  const growth = after.classes
    .map((item) => ({
      name: item.name,
      count: item.count - (old.get(item.name)?.count ?? 0),
      size: item.self - (old.get(item.name)?.self ?? 0),
      fresh: fresh.get(item.name),
    }))
    .filter((item) => item.fresh && (item.count > 0 || item.fresh.detached) && !internal(item.name))
    .sort(
      (a, b) =>
        Number(Boolean(b.fresh?.detached)) - Number(Boolean(a.fresh?.detached)) || b.size - a.size,
    );
  const leaked = growth.reduce((sum, item) => sum + (item.fresh?.detached ?? 0), 0);
  return [
    `Snapshot ${before.number} to ${after.number}: ${bytes(before.size)} to ${bytes(after.size)}${leaked ? `, ${plural(leaked, "NEW detached DOM node")}` : ", no new detached DOM nodes"}.`,
    "Constructor: new objects, change in count and own size, one to inspect",
    ...growth.slice(0, 12).map((item) => {
      const sample = item.fresh?.largest ?? 0;
      const detached = item.fresh?.detached ? `, ${item.fresh.detached} detached` : "";
      return `${item.name.slice(0, 60)}: ${item.fresh?.count} new${detached}, ${item.count >= 0 ? "+" : ""}${item.count}, ${item.size >= 0 ? "+" : "-"}${bytes(Math.abs(item.size))}, @${graph.id(sample)}`;
    }),
    'Call browser_memory with operation "retainers" and an id to see what keeps it alive.',
  ].join("\n");
}

export function retainers(
  page: Page,
  {
    id,
    className,
    number,
  }: { id?: number | undefined; className?: string | undefined; number?: number | undefined },
): string {
  const snapshot = snapshotOf(page, number);
  const { graph } = snapshot;
  const sizes = graph.retained();
  let node = id === undefined ? undefined : graph.nodeOf(id);
  if (id === undefined && className) {
    const wanted = className.toLowerCase();
    // A detached instance says more about a leak than the largest live one.
    const score = (item: number) => (graph.detached(item) ? 1e15 : 0) + (sizes[item] ?? 0);
    for (let item = 0; item < graph.count; item += 1) {
      if (graph.className(item).toLowerCase() !== wanted) continue;
      if (node === undefined || score(item) > score(node)) node = item;
    }
  }
  if (node === undefined)
    throw new Error(
      `Snapshot ${snapshot.number} has no such object. Call browser_memory with operation "summary" for ids and constructor names.`,
    );
  const path = graph.path(node);
  return [
    `${graph.name(node).slice(0, 80)} @${graph.id(node)} in snapshot ${snapshot.number}: retains ${bytes(sizes[node] ?? 0)}${graph.detached(node) ? ", detached from the document" : ""}.`,
    path.length
      ? "Kept alive by, from a root down to it:"
      : "Only weak references are left; it can be collected.",
    ...path.slice(-14).map((step, index) => `${"  ".repeat(Math.min(index, 6))}${step}`),
  ].join("\n");
}
