import { type AtlasCanvas, AtlasCanvasSchema } from "../../../../shared/atlas";
import { phone } from "../phone.svelte";
import type { DocumentBuffer } from "./document.svelte";

type Node = AtlasCanvas["nodes"][number];
type Edge = AtlasCanvas["edges"][number];
type Point = { x: number; y: number };
type Drag = {
  start: Point;
  mode: "move" | "resize" | "connect" | "pan";
  node?: Node;
  origin: Point;
  positions: Map<string, Point>;
};
const presets = ["--error", "--warning", "--success", "--primary", "--add", "--del"];
export const color = (key?: string) => `var(${presets[Number(key) - 1] ?? "--line-strong"})`;
export const domain = (url: string) => (URL.canParse(url) ? new URL(url).hostname : url);
function point(node: Node, side: Edge["fromSide"]) {
  return {
    x: node.x + node.width * (side === "left" ? 0 : side === "right" ? 1 : 0.5),
    y: node.y + node.height * (side === "top" ? 0 : side === "bottom" ? 1 : 0.5),
  };
}
export function wire(a: Point, b: Point) {
  const x = (a.x + b.x) / 2;
  return {
    x,
    y: (a.y + b.y) / 2,
    d: `M${a.x} ${a.y} C${x} ${a.y} ${x} ${b.y} ${b.x} ${b.y}`,
  };
}
export class CanvasModel {
  data = $state<AtlasCanvas>({ nodes: [], edges: [] });
  zoom = $state(1);
  x = $state(0);
  y = $state(0);
  selected = $state<string[]>([]);
  editing = $state("");
  pending = $state<{ a: Point; b: Point }>();
  #drag: Drag | undefined;
  #touch = new Map<number, Point>();
  #last = "";
  #moved = false;
  constructor(
    private doc: DocumentBuffer,
    readonly host: HTMLElement,
    private open: (node: Node, e: PointerEvent) => void,
  ) {
    this.load(doc.text);
    this.fit();
  }
  load(text: string) {
    if (this.#last === text) return;
    this.#last = text;
    this.data = AtlasCanvasSchema.parse(JSON.parse(text));
    this.selected = [];
  }
  save() {
    this.#last = JSON.stringify(this.data, null, 2);
    this.doc.edit(this.#last);
  }
  fit() {
    const nodes = this.data.nodes;
    if (!nodes.length) return;
    const left = Math.min(...nodes.map((n) => n.x)),
      top = Math.min(...nodes.map((n) => n.y));
    const w = Math.max(...nodes.map((n) => n.x + n.width)) - left;
    const h = Math.max(...nodes.map((n) => n.y + n.height)) - top;
    this.zoom = Math.min(
      2,
      Math.max(0.25, Math.min((this.host.clientWidth - 64) / w, (this.host.clientHeight - 64) / h)),
    );
    this.x = (this.host.clientWidth - w * this.zoom) / 2 - left * this.zoom;
    this.y = (this.host.clientHeight - h * this.zoom) / 2 - top * this.zoom;
  }
  local(e: MouseEvent) {
    const r = this.host.getBoundingClientRect();
    return { x: e.clientX - r.left, y: e.clientY - r.top };
  }
  world(p: Point) {
    return { x: (p.x - this.x) / this.zoom, y: (p.y - this.y) / this.zoom };
  }
  scale(factor: number, p: Point) {
    const w = this.world(p);
    this.zoom = Math.min(2, Math.max(0.25, this.zoom * factor));
    this.x = p.x - w.x * this.zoom;
    this.y = p.y - w.y * this.zoom;
  }
  path(edge: Edge) {
    const a = this.data.nodes.find((n) => n.id === edge.fromNode),
      b = this.data.nodes.find((n) => n.id === edge.toNode);
    if (a && b) return wire(point(a, edge.fromSide ?? "right"), point(b, edge.toSide ?? "left"));
  }
  /** `at` is the node's top left corner in the host's own pixels. */
  add(at: Point, file?: string) {
    if (phone.current) return;
    const id = crypto.randomUUID();
    const base = { ...this.world(at), width: 250, height: 138, id };
    this.data.nodes.push(
      file ? { ...base, type: "file", file } : { ...base, type: "text", text: "" },
    );
    this.selected = [id];
    if (!file) this.editing = id;
    this.save();
  }
  remove() {
    if (phone.current || this.editing) return;
    const ids = this.selected;
    this.data.nodes = this.data.nodes.filter((n) => !ids.includes(n.id));
    this.data.edges = this.data.edges.filter(
      (e) => !ids.includes(e.id) && !ids.includes(e.fromNode) && !ids.includes(e.toNode),
    );
    this.selected = [];
    this.save();
  }
  start(e: PointerEvent) {
    const el = e.target;
    if (!(el instanceof Element) || el.closest("input,textarea,button") || e.button !== 0) return;
    const id = el.closest<HTMLElement>("[data-node]")?.dataset.node;
    const edge = el.closest<SVGElement>("[data-edge]")?.dataset.edge;
    const node = this.data.nodes.find((n) => n.id === id);
    const start = this.local(e);
    this.host.focus();
    this.host.setPointerCapture(e.pointerId);
    this.#touch.set(e.pointerId, start);
    this.#moved = this.#touch.size > 1;
    const mode =
      !node || phone.current || this.#touch.size > 1
        ? "pan"
        : el.hasAttribute("data-size")
          ? "resize"
          : el.hasAttribute("data-connect")
            ? "connect"
            : "move";
    const next = id ?? edge;
    if (next && e.shiftKey)
      this.selected = this.selected.includes(next)
        ? this.selected.filter((k) => k !== next)
        : [...this.selected, next];
    else if (!next || !this.selected.includes(next)) this.selected = next ? [next] : [];
    this.#drag = {
      mode,
      start,
      origin: { x: this.x, y: this.y },
      positions: new Map(this.data.nodes.map((n) => [n.id, { x: n.x, y: n.y }])),
      ...(node ? { node } : {}),
    };
  }
  move(e: PointerEvent) {
    const drag = this.#drag;
    if (!drag || !this.#touch.has(e.pointerId)) return;
    const p = this.local(e);
    const old = this.#touch.get(e.pointerId);
    this.#touch.set(e.pointerId, p);
    const other = [...this.#touch].find(([id]) => id !== e.pointerId)?.[1];
    if (other && old) {
      this.#moved = true;
      const distance = (v: Point) => Math.hypot(other.x - v.x, other.y - v.y);
      this.scale(distance(p) / Math.max(1, distance(old)), other);
      return;
    }
    const dx = p.x - drag.start.x,
      dy = p.y - drag.start.y;
    if (!this.#moved && Math.hypot(dx, dy) < 3) return;
    this.#moved = true;
    const node = drag.node;
    if (drag.mode === "pan") {
      this.x = drag.origin.x + dx;
      this.y = drag.origin.y + dy;
    } else if (node && drag.mode === "resize") {
      const end = this.world(p);
      node.width = Math.max(100, end.x - node.x);
      node.height = Math.max(60, end.y - node.y);
    } else if (node && drag.mode === "connect") {
      this.pending = { a: point(node, "right"), b: this.world(p) };
    } else {
      for (const item of this.data.nodes) {
        const origin = drag.positions.get(item.id);
        if (!origin || !this.selected.includes(item.id)) continue;
        item.x = origin.x + dx / this.zoom;
        item.y = origin.y + dy / this.zoom;
      }
    }
  }
  end(e: PointerEvent) {
    this.#touch.delete(e.pointerId);
    const drag = this.#drag;
    this.#drag = undefined;
    if (!drag) return;
    if (!this.#moved && drag.node && !e.shiftKey && e.type === "pointerup") this.open(drag.node, e);
    if (this.pending && drag.node) {
      const target = document
        .elementFromPoint(e.clientX, e.clientY)
        ?.closest<HTMLElement>("[data-node]")?.dataset.node;
      if (target && target !== drag.node.id && e.type === "pointerup") {
        const id = crypto.randomUUID();
        this.data.edges.push({
          id,
          fromNode: drag.node.id,
          toNode: target,
          fromSide: "right",
          toSide: "left",
        });
        this.selected = [id];
        this.editing = id;
      }
      this.pending = undefined;
    }
    if (drag.mode !== "pan" && this.#moved) this.save();
  }
}
