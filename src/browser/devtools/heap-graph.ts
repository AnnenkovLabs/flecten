import type { HeapData } from "./heap-parse";

export interface ClassTotals {
  name: string;
  count: number;
  self: number;
  retained: number;
  detached: number;
}

const GROUPED: Record<string, string> = {
  hidden: "(system)",
  "object shape": "(object shape)",
  code: "(compiled code)",
  array: "(array)",
  string: "(string)",
  "concatenated string": "(string)",
  "sliced string": "(string)",
  closure: "(closure)",
  regexp: "(regexp)",
  number: "(number)",
  symbol: "(symbol)",
  bigint: "(bigint)",
};

/** A parsed snapshot as a graph; nodes are numbered from 0, node 0 is the root. */
export class HeapGraph {
  readonly count: number;
  private readonly width: number;
  private readonly edgeWidth: number;
  private readonly firstEdge: Uint32Array;
  private readonly at: Record<string, number>;
  private readonly edgeAt: Record<string, number>;
  private readonly weak: number;
  private retainedSizes: Float64Array | undefined;
  private dominatorOf: Int32Array | undefined;

  constructor(private readonly data: HeapData) {
    this.width = data.nodeFields.length;
    this.edgeWidth = data.edgeFields.length;
    this.count = data.nodes.length / this.width;
    this.at = Object.fromEntries(data.nodeFields.map((name, index) => [name, index]));
    this.edgeAt = Object.fromEntries(data.edgeFields.map((name, index) => [name, index]));
    this.weak = data.edgeTypes.indexOf("weak");
    this.firstEdge = new Uint32Array(this.count + 1);
    for (let node = 0; node < this.count; node += 1)
      this.firstEdge[node + 1] = (this.firstEdge[node] ?? 0) + this.field(node, "edge_count");
  }

  private field(node: number, name: string): number {
    return this.data.nodes[node * this.width + (this.at[name] ?? -1)] ?? 0;
  }

  private edgeField(edge: number, name: string): number {
    return this.data.edges[edge * this.edgeWidth + (this.edgeAt[name] ?? -1)] ?? 0;
  }

  private child(edge: number): number {
    return this.edgeField(edge, "to_node") / this.width;
  }

  private strong(edge: number): boolean {
    return this.edgeField(edge, "type") !== this.weak;
  }

  id(node: number): number {
    return this.field(node, "id");
  }

  selfSize(node: number): number {
    return this.field(node, "self_size");
  }

  type(node: number): string {
    return this.data.nodeTypes[this.field(node, "type")] ?? "";
  }

  name(node: number): string {
    return this.data.strings[this.field(node, "name")] ?? "";
  }

  detached(node: number): boolean {
    return this.field(node, "detachedness") === 2 || this.name(node).startsWith("Detached ");
  }

  className(node: number): string {
    const name = this.name(node);
    const plain = name.startsWith("Detached ") ? name.slice("Detached ".length) : name;
    // DOM nodes carry their markup or address in the name; the kind is what comes before it.
    if (plain.startsWith("<")) return `${plain.split(" ")[0]?.split(">")[0]}>`;
    return GROUPED[this.type(node)] ?? plain.split(" / ")[0] ?? plain;
  }

  nodeOf(id: number): number | undefined {
    for (let node = 0; node < this.count; node += 1) if (this.id(node) === id) return node;
    return undefined;
  }

  /** Immediate dominators (Cooper, Harvey, Kennedy) and from them the retained sizes. */
  retained(): Float64Array {
    if (this.retainedSizes) return this.retainedSizes;
    const order = new Int32Array(this.count);
    const number = new Int32Array(this.count).fill(-1);
    const stack = new Int32Array(this.count);
    const cursor = new Uint32Array(this.count);
    const seen = new Uint8Array(this.count);
    let depth = 1;
    let visited = 0;
    seen[0] = 1;
    cursor[0] = this.firstEdge[0] ?? 0;
    while (depth) {
      const node = stack[depth - 1] ?? 0;
      const edge = cursor[node] ?? 0;
      if (edge < (this.firstEdge[node + 1] ?? 0)) {
        cursor[node] = edge + 1;
        const next = this.child(edge);
        if (this.strong(edge) && !seen[next]) {
          seen[next] = 1;
          cursor[next] = this.firstEdge[next] ?? 0;
          stack[depth++] = next;
        }
        continue;
      }
      depth -= 1;
      number[node] = visited;
      order[visited++] = node;
    }

    const start = new Uint32Array(this.count + 1);
    const eachEdge = (take: (from: number, to: number) => void) => {
      for (let i = 0; i < visited; i += 1) {
        const from = order[i] ?? 0;
        for (let e = this.firstEdge[from] ?? 0; e < (this.firstEdge[from + 1] ?? 0); e += 1)
          if (this.strong(e)) take(from, this.child(e));
      }
    };
    eachEdge((_, to) => {
      start[to + 1] = (start[to + 1] ?? 0) + 1;
    });
    for (let node = 0; node < this.count; node += 1)
      start[node + 1] = (start[node + 1] ?? 0) + (start[node] ?? 0);
    const predecessors = new Int32Array(start[this.count] ?? 0);
    const next = start.slice(0, this.count);
    eachEdge((from, to) => {
      const slot = next[to] ?? 0;
      predecessors[slot] = from;
      next[to] = slot + 1;
    });

    const dominator = new Int32Array(this.count).fill(-1);
    dominator[0] = 0;
    const meet = (left: number, right: number) => {
      let a = left;
      let b = right;
      while (a !== b) {
        while ((number[a] ?? 0) < (number[b] ?? 0)) a = dominator[a] ?? 0;
        while ((number[b] ?? 0) < (number[a] ?? 0)) b = dominator[b] ?? 0;
      }
      return a;
    };
    for (let changed = true; changed; ) {
      changed = false;
      for (let i = visited - 2; i >= 0; i -= 1) {
        const node = order[i] ?? 0;
        let found = -1;
        for (let p = start[node] ?? 0; p < (start[node + 1] ?? 0); p += 1) {
          const from = predecessors[p] ?? 0;
          if (dominator[from] === -1) continue;
          found = found === -1 ? from : meet(from, found);
        }
        if (dominator[node] !== found) {
          dominator[node] = found;
          changed = true;
        }
      }
    }

    const sizes = new Float64Array(this.count);
    for (let node = 0; node < this.count; node += 1) sizes[node] = this.selfSize(node);
    for (let i = 0; i < visited - 1; i += 1) {
      const node = order[i] ?? 0;
      const above = dominator[node] ?? 0;
      sizes[above] = (sizes[above] ?? 0) + (sizes[node] ?? 0);
    }
    this.dominatorOf = dominator;
    this.retainedSizes = sizes;
    return sizes;
  }

  /** Totals by constructor; an object inside another of its own kind is retained only once. */
  classes(): ClassTotals[] {
    const sizes = this.retained();
    const dominator = this.dominatorOf ?? new Int32Array(this.count);
    const first = new Int32Array(this.count).fill(-1);
    const sibling = new Int32Array(this.count).fill(-1);
    for (let node = this.count - 1; node > 0; node -= 1) {
      const above = dominator[node] ?? -1;
      if (above < 0) continue;
      sibling[node] = first[above] ?? -1;
      first[above] = node;
    }
    const totals = new Map<string, ClassTotals & { open: number }>();
    const of = (node: number) => {
      const name = this.className(node);
      let entry = totals.get(name);
      if (!entry) {
        entry = { name, count: 0, self: 0, retained: 0, detached: 0, open: 0 };
        totals.set(name, entry);
      }
      return entry;
    };
    // A positive entry enters a node, its complement leaves it again.
    const stack = [0];
    while (stack.length) {
      const item = stack.pop() ?? 0;
      if (item < 0) {
        of(~item).open -= 1;
        continue;
      }
      const entry = of(item);
      entry.count += 1;
      entry.self += this.selfSize(item);
      if (this.detached(item)) entry.detached += 1;
      if (!entry.open) entry.retained += sizes[item] ?? 0;
      entry.open += 1;
      stack.push(~item);
      for (let next = first[item] ?? -1; next >= 0; next = sibling[next] ?? -1) stack.push(next);
    }
    return [...totals.values()]
      .filter((entry) => entry.name !== "")
      .map(({ open: _, ...entry }) => entry);
  }

  private isGlobal(node: number): boolean {
    const name = this.name(node);
    return this.type(node) === "object" && (name === "Window" || name.includes("JSGlobalObject"));
  }

  private label(node: number): string {
    const name = this.name(node);
    const type = this.type(node);
    if (this.isGlobal(node)) return name.split(" / ")[0] ?? name;
    if (type === "closure") return `function ${name || "(anonymous)"}`;
    if (type.endsWith("string")) return `"${name.slice(0, 40)}"`;
    return name.slice(0, 80) || `(${type})`;
  }

  private edgeLabel(edge: number): string {
    const type = this.data.edgeTypes[this.edgeField(edge, "type")] ?? "";
    const value = this.edgeField(edge, "name_or_index");
    if (type === "element" || type === "hidden") return `[${value}]`;
    const name = this.data.strings[value] ?? "";
    if (type === "context") return `variable ${name}`;
    return type === "internal" ? `internal ${name}` : `.${name}`;
  }

  /**
   * The shortest chain of references that keeps a node alive, from a root to the node.
   * Paths through global objects win over those through the engine's own roots.
   */
  path(target: number): string[] {
    const from = new Int32Array(this.count).fill(-1);
    const by = new Int32Array(this.count).fill(-1);
    from[0] = 0;
    const walk = (queue: number[]) => {
      for (let head = 0; head < queue.length; head += 1) {
        const node = queue[head] ?? 0;
        for (let e = this.firstEdge[node] ?? 0; e < (this.firstEdge[node + 1] ?? 0); e += 1) {
          const next = this.child(e);
          if (!this.strong(e) || from[next] !== -1) continue;
          from[next] = node;
          by[next] = e;
          queue.push(next);
        }
      }
    };
    const globals: number[] = [];
    for (let node = 1; node < this.count; node += 1) {
      if (!this.isGlobal(node)) continue;
      from[node] = 0;
      globals.push(node);
    }
    walk(globals);
    walk([0]);
    if (from[target] === -1) return [];
    const steps = [`${this.label(target)} @${this.id(target)}`];
    for (let node = target; node !== 0; node = from[node] ?? 0) {
      const parent = from[node] ?? 0;
      if (parent !== 0) steps.unshift(`${this.label(parent)} ${this.edgeLabel(by[node] ?? 0)}`);
    }
    return steps;
  }
}
